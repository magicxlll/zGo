# Hunspell Vietnamese Dictionaries

These dictionaries are compiled into static Finite State Transducers (`fst::Set`) at build time by `crates/zgo-core/build.rs` and embedded directly into the binary/DLL without external runtime files (supporting Windows AppContainer `S-1-15-2-1`).

- `vi-DauMoi.dic`: Vietnamese modern tone placement (`oà`, `uý`), sourced from `xmannv/hunspell-vi`.
- `vi-DauCu.dic`: Vietnamese traditional/classic tone placement (`òa`, `úy`), sourced from `xmannv/hunspell-vi`.
