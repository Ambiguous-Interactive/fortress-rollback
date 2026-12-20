use super::*;

#[test]
fn test_mutex_basic() {
    model(|| {
        let mutex = Arc::new(Mutex::new(0));
        let mutex2 = mutex.clone();

        let handle = thread::spawn(move || {
            let mut guard = mutex2.lock();
            *guard += 1;
        });

        {
            let mut guard = mutex.lock();
            *guard += 1;
        }

        handle.join().unwrap();

        let final_value = *mutex.lock();
        assert_eq!(final_value, 2);
    });
}

#[test]
fn test_concurrent_reads_writes() {
    model(|| {
        let data = Arc::new(Mutex::new(vec![1, 2, 3]));
        let data2 = data.clone();

        let reader = thread::spawn(move || {
            let guard = data2.lock();
            guard.len()
        });

        {
            let mut guard = data.lock();
            guard.push(4);
        }

        let len = reader.join().unwrap();
        // Length could be 3 or 4 depending on interleaving
        assert!(len == 3 || len == 4);
    });
}
