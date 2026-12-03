use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    static GLOBAL_GENERATION: Cell<u64> = const { Cell::new(0) };
    static TRACKING_STACK: RefCell<Vec<Vec<Rc<Cell<u64>>>>> = const { RefCell::new(Vec::new()) };
}

/// Returns the current thread-local reactive mutation generation.
pub fn reactive_generation() -> u64 {
    GLOBAL_GENERATION.with(Cell::get)
}

fn bump_global_generation() {
    GLOBAL_GENERATION.with(|g| g.set(g.get().wrapping_add(1)));
}

fn record_dependency(version_cell: &Rc<Cell<u64>>) {
    TRACKING_STACK.with(|stack| {
        if let Some(frame) = stack.borrow_mut().last_mut() {
            let already_tracked = frame
                .iter()
                .any(|existing| Rc::ptr_eq(existing, version_cell));
            if !already_tracked {
                frame.push(Rc::clone(version_cell));
            }
        }
    });
}

/// Shared dirty flag indicating whether any tracked state in a scope has changed.
#[derive(Clone, Default)]
pub struct DirtyFlag {
    dirty: Rc<Cell<bool>>,
}

impl DirtyFlag {
    /// Creates a new dirty flag with the given initial state.
    pub fn new(initial: bool) -> Self {
        Self {
            dirty: Rc::new(Cell::new(initial)),
        }
    }

    /// Marks the flag as dirty.
    pub fn mark(&self) {
        self.dirty.set(true);
    }

    /// Returns `true` if dirty without clearing it.
    pub fn is_dirty(&self) -> bool {
        self.dirty.get()
    }

    /// Returns `true` if dirty and resets the flag to `false`.
    pub fn take(&self) -> bool {
        let was_dirty = self.dirty.get();
        self.dirty.set(false);
        was_dirty
    }
}

/// Scope that creates signals bound to a shared [`DirtyFlag`].
#[derive(Clone, Default)]
pub struct ReactiveScope {
    dirty: DirtyFlag,
}

impl ReactiveScope {
    /// Creates a new reactive scope.
    pub fn new() -> Self {
        Self {
            dirty: DirtyFlag::new(false),
        }
    }

    /// Creates a [`Signal`] associated with this scope's dirty flag.
    pub fn signal<T>(&self, value: T) -> Signal<T> {
        Signal::with_dirty_flag(value, self.dirty.clone())
    }

    /// Returns a clone of the scope's [`DirtyFlag`].
    pub fn dirty_flag(&self) -> DirtyFlag {
        self.dirty.clone()
    }
}

/// Handle representing an active signal subscription.
#[derive(Clone)]
pub struct Subscription {
    active: Rc<Cell<bool>>,
}

impl Subscription {
    /// Cancels this subscription so future updates no longer invoke its callback.
    pub fn unsubscribe(&self) {
        self.active.set(false);
    }

    /// Returns whether this subscription is still active.
    pub fn is_active(&self) -> bool {
        self.active.get()
    }
}

type SubscriberCallback<T> = Rc<dyn Fn(&T)>;

struct SubscriberEntry<T> {
    active: Rc<Cell<bool>>,
    callback: SubscriberCallback<T>,
}

struct SignalInner<T> {
    value: T,
    version: Rc<Cell<u64>>,
    dirty_flags: Vec<DirtyFlag>,
    subscribers: Vec<SubscriberEntry<T>>,
}

/// Fine-grained reactive state container.
///
/// Cloning a `Signal` is cheap and shares the same underlying value.
pub struct Signal<T> {
    inner: Rc<RefCell<SignalInner<T>>>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<T> Signal<T> {
    /// Creates a new reactive signal with an initial value.
    pub fn new(value: T) -> Self {
        Self {
            inner: Rc::new(RefCell::new(SignalInner {
                value,
                version: Rc::new(Cell::new(1)),
                dirty_flags: Vec::new(),
                subscribers: Vec::new(),
            })),
        }
    }

    /// Creates a new signal bound to the given [`DirtyFlag`].
    pub fn with_dirty_flag(value: T, flag: DirtyFlag) -> Self {
        Self {
            inner: Rc::new(RefCell::new(SignalInner {
                value,
                version: Rc::new(Cell::new(1)),
                dirty_flags: vec![flag],
                subscribers: Vec::new(),
            })),
        }
    }

    /// Attaches an additional [`DirtyFlag`] notified whenever this signal changes.
    pub fn attach_dirty_flag(&self, flag: DirtyFlag) {
        self.inner.borrow_mut().dirty_flags.push(flag);
    }

    /// Returns the current mutation version of this signal.
    pub fn version(&self) -> u64 {
        self.inner.borrow().version.get()
    }

    /// Borrows the current value inside a closure and tracks this signal as a dependency.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let version_cell = {
            let inner = self.inner.borrow();
            Rc::clone(&inner.version)
        };
        record_dependency(&version_cell);
        let inner = self.inner.borrow();
        f(&inner.value)
    }

    /// Replaces the stored value and notifies subscribers.
    pub fn set(&self, value: T) {
        self.update(|slot| *slot = value);
    }

    /// Mutates the stored value in place and notifies subscribers.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        let (flags, callbacks) = {
            let mut inner = self.inner.borrow_mut();
            f(&mut inner.value);
            let next_version = inner.version.get().wrapping_add(1);
            inner.version.set(next_version);
            inner.subscribers.retain(|sub| sub.active.get());
            let callbacks: Vec<SubscriberCallback<T>> = inner
                .subscribers
                .iter()
                .map(|sub| Rc::clone(&sub.callback))
                .collect();
            let flags = inner.dirty_flags.clone();
            (flags, callbacks)
        };

        bump_global_generation();
        for flag in flags {
            flag.mark();
        }
        if !callbacks.is_empty() {
            let inner = self.inner.borrow();
            for cb in callbacks {
                cb(&inner.value);
            }
        }
    }

    /// Registers a subscriber callback invoked whenever the signal is mutated.
    pub fn subscribe(&self, callback: impl Fn(&T) + 'static) -> Subscription {
        let active = Rc::new(Cell::new(true));
        self.inner.borrow_mut().subscribers.push(SubscriberEntry {
            active: Rc::clone(&active),
            callback: Rc::new(callback),
        });
        Subscription { active }
    }

    /// Creates a derived [`Computed`] value transformed from this signal.
    pub fn map<U: Clone + 'static>(&self, f: impl Fn(&T) -> U + 'static) -> Computed<U>
    where
        T: 'static,
    {
        let signal = self.clone();
        Computed::new(move || signal.with(&f))
    }
}

impl<T: Clone> Signal<T> {
    /// Returns a cloned copy of the current value and records a reactive dependency.
    pub fn get(&self) -> T {
        self.with(Clone::clone)
    }
}

struct ComputedInner<T> {
    compute: Rc<dyn Fn() -> T>,
    cached: Option<T>,
    deps: Vec<(Rc<Cell<u64>>, u64)>,
}

/// Memoized derived reactive value that recomputes only when upstream signals change.
pub struct Computed<T> {
    inner: Rc<RefCell<ComputedInner<T>>>,
}

impl<T> Clone for Computed<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<T: Clone + 'static> Computed<T> {
    /// Creates a new computed value from a pure derivation closure.
    ///
    /// Any [`Signal`] read during execution of `compute` is automatically tracked.
    pub fn new(compute: impl Fn() -> T + 'static) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ComputedInner {
                compute: Rc::new(compute),
                cached: None,
                deps: Vec::new(),
            })),
        }
    }

    /// Returns the derived value, recomputing if any dependency changed since the last read.
    pub fn get(&self) -> T {
        let needs_recompute = {
            let inner = self.inner.borrow();
            if inner.cached.is_none() {
                true
            } else {
                inner
                    .deps
                    .iter()
                    .any(|(cell, recorded_version)| cell.get() != *recorded_version)
            }
        };

        if !needs_recompute {
            let inner = self.inner.borrow();
            for (cell, _) in &inner.deps {
                record_dependency(cell);
            }
            return inner
                .cached
                .as_ref()
                .expect("cached value must exist when not recomputing")
                .clone();
        }

        let compute = Rc::clone(&self.inner.borrow().compute);
        TRACKING_STACK.with(|stack| stack.borrow_mut().push(Vec::new()));
        let value = compute();
        let tracked_cells = TRACKING_STACK
            .with(|stack| stack.borrow_mut().pop())
            .unwrap_or_default();

        let deps: Vec<(Rc<Cell<u64>>, u64)> = tracked_cells
            .into_iter()
            .map(|cell| {
                let version = cell.get();
                record_dependency(&cell);
                (cell, version)
            })
            .collect();

        let mut inner = self.inner.borrow_mut();
        inner.deps = deps;
        inner.cached = Some(value.clone());
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn signal_updates_and_notifies() {
        let scope = ReactiveScope::new();
        let count = scope.signal(0);
        let observed = Rc::new(Cell::new(0));
        let observed_clone = Rc::clone(&observed);
        let sub = count.subscribe(move |v| observed_clone.set(*v));

        assert!(!scope.dirty_flag().is_dirty());
        count.set(42);
        assert_eq!(count.get(), 42);
        assert_eq!(observed.get(), 42);
        assert!(scope.dirty_flag().take());
        assert!(!scope.dirty_flag().is_dirty());

        sub.unsubscribe();
        count.set(100);
        assert_eq!(observed.get(), 42);
    }

    #[test]
    fn computed_memoizes_until_dependency_changes() {
        let count = Signal::new(2);
        let evals = Rc::new(Cell::new(0));
        let evals_clone = Rc::clone(&evals);
        let count_clone = count.clone();

        let doubled = Computed::new(move || {
            evals_clone.set(evals_clone.get() + 1);
            count_clone.get() * 2
        });

        assert_eq!(doubled.get(), 4);
        assert_eq!(doubled.get(), 4);
        assert_eq!(evals.get(), 1);

        count.set(5);
        assert_eq!(doubled.get(), 10);
        assert_eq!(evals.get(), 2);
    }
}
