//! Runs prepared provider candidates: free providers are hedged, paid ones only used on failure,
//! and the engine lock is never held while waiting for the network.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{TranslateConfig, TranslateProviderKind};
use crate::engine::{
    PreparedCandidate, PreparedPlan, TranslateEngine, TranslationOutput, TranslationRequest,
};
use crate::error::TranslateError;
use crate::providers::{ApiKeyLookup, HttpResponse, HttpTransport, parse_response};

/// Head start of a free provider before the next free one is asked as well.
pub const HEDGE_DELAY: Duration = Duration::from_millis(600);
/// Longer than any provider timeout; only reached if a transport never returns.
const GIVE_UP: Duration = Duration::from_secs(60);

fn lock(engine: &Mutex<TranslateEngine>) -> MutexGuard<'_, TranslateEngine> {
    engine.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sends every chunk of one candidate and checks that each response is usable.
fn fetch(
    candidate: &PreparedCandidate,
    transport: &dyn HttpTransport,
) -> Result<Vec<HttpResponse>, TranslateError> {
    let kind = TranslateProviderKind::from_id(&candidate.provider_id)
        .ok_or_else(|| TranslateError::InvalidConfig(candidate.provider_id.clone()))?;
    candidate
        .requests
        .iter()
        .map(|request| {
            let response = transport.send(request)?;
            parse_response(kind, &response)?;
            Ok(response)
        })
        .collect()
}

/// Translates `req`, locking `engine` only to build the plan and to store the result.
pub fn translate_shared<T>(
    engine: &Mutex<TranslateEngine>,
    req: &TranslationRequest,
    cfg: &TranslateConfig,
    keys: Option<&dyn ApiKeyLookup>,
    transport: &Arc<T>,
    hedge_delay: Duration,
) -> Result<TranslationOutput, TranslateError>
where
    T: HttpTransport + Send + Sync + 'static,
{
    let started = Instant::now();
    let plan = lock(engine).prepare_plan(req, cfg, keys)?;
    let (meta, candidates) = match plan {
        PreparedPlan::CacheHit { output } => return Ok(output),
        PreparedPlan::Requests { meta, candidates } => (meta, candidates),
    };

    let (tx, rx) = mpsc::channel();
    let mut errors = Vec::new();
    let mut next = 0usize;
    let mut running = 0usize;
    loop {
        if next < candidates.len() && (running == 0 || !candidates[next].is_ai) {
            let index = next;
            let candidate = candidates[index].clone();
            let transport = Arc::clone(transport);
            let tx = tx.clone();
            let spawned = thread::Builder::new()
                .name("zgo-translate-http".into())
                .spawn(move || {
                    let _ = tx.send((index, fetch(&candidate, transport.as_ref())));
                });
            next += 1;
            match spawned {
                Ok(_) => running += 1,
                Err(err) => errors.push(err.to_string()),
            }
        }
        if running == 0 {
            if next < candidates.len() {
                continue;
            }
            return Err(TranslateError::AllProvidersFailed(errors.join(" | ")));
        }

        let can_hedge = candidates.get(next).is_some_and(|c| !c.is_ai);
        let wait = if can_hedge { hedge_delay } else { GIVE_UP };
        match rx.recv_timeout(wait) {
            Ok((index, Ok(responses))) => {
                let elapsed_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                return lock(engine).commit_responses(
                    cfg,
                    &meta,
                    &candidates[index],
                    &responses,
                    elapsed_ms,
                );
            }
            Ok((index, Err(err))) => {
                running -= 1;
                let id = &candidates[index].provider_id;
                lock(engine).note_failure(id);
                errors.push(format!("{id}: {err}"));
            }
            Err(RecvTimeoutError::Timeout) if can_hedge => {}
            Err(_) => {
                errors.push("timeout".into());
                return Err(TranslateError::AllProvidersFailed(errors.join(" | ")));
            }
        }
    }
}
