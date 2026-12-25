import Foundation

/// A value guarded by an unfair lock, whose waiters lend their priority to the holder.
final class Protected<Value> {
    private let lock: os_unfair_lock_t
    private var value: Value

    init(_ value: Value) {
        self.value = value
        lock = .allocate(capacity: 1)
        lock.initialize(to: os_unfair_lock())
    }

    deinit {
        lock.deinitialize(count: 1)
        lock.deallocate()
    }

    func withLock<T>(_ body: (inout Value) throws -> T) rethrows -> T {
        os_unfair_lock_lock(lock)
        defer { os_unfair_lock_unlock(lock) }
        return try body(&value)
    }

    /// Returns nil without waiting when another thread holds the lock.
    func withLockIfAvailable<T>(_ body: (inout Value) throws -> T) rethrows -> T? {
        guard os_unfair_lock_trylock(lock) else { return nil }
        defer { os_unfair_lock_unlock(lock) }
        return try body(&value)
    }

    var current: Value { withLock { $0 } }
}

/// A thread that only serves a run loop, for event taps and accessibility observers.
final class RunLoopThread {
    private(set) var runLoop: CFRunLoop!

    init(name: String, qos: QualityOfService) {
        let ready = DispatchSemaphore(value: 0)
        let thread = Thread { [weak self] in
            let current = RunLoop.current
            self?.runLoop = current.getCFRunLoop()
            // A run loop without any source returns immediately.
            current.add(NSMachPort(), forMode: .common)
            ready.signal()
            CFRunLoopRun()
        }
        thread.name = name
        thread.qualityOfService = qos
        thread.start()
        ready.wait()
    }

    deinit {
        CFRunLoopStop(runLoop)
    }

    func perform(_ block: @escaping () -> Void) {
        CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue, block)
        CFRunLoopWakeUp(runLoop)
    }

    /// Waits until everything already running on the thread has finished, at most `timeout` seconds.
    func drain(timeout: TimeInterval) {
        let done = DispatchSemaphore(value: 0)
        perform { done.signal() }
        _ = done.wait(timeout: .now() + timeout)
    }
}
