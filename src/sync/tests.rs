use super::*;

#[test]
fn test_mutex_basic() {
    let mutex = Arc::new(Mutex::new(0));
    {
        let mut guard = mutex.lock();
        *guard = 42;
    }
    assert_eq!(*mutex.lock(), 42);
}

#[test]
fn test_model_runs_closure() {
    let mut called = false;
    model(|| {
        called = true;
    });
    assert!(called);
}
