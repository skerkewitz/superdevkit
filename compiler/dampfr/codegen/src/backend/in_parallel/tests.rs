use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn map_keeps_the_order_of_the_items() {
    let items: Vec<u64> = (0..1000).collect();
    assert_eq!(map(8, &items, |&x| x * x), items.iter().map(|x| x * x).collect::<Vec<_>>());
}

#[test]
fn map_of_nothing_is_nothing() {
    let none: Vec<u8> = Vec::new();
    assert!(map(8, &none, |&x| x).is_empty());
}

// a diamond and a chain: 0 and 1 first, 2 after both, 3 after 2; 4 alone
fn before(i: usize) -> Vec<usize> {
    match i {
        2 => vec![0, 1],
        3 => vec![2],
        _ => vec![],
    }
}

#[test]
fn an_item_starts_after_those_before_it_are_done() {
    let done: Vec<AtomicUsize> = (0..5).map(|_| AtomicUsize::new(0)).collect();
    let clock = AtomicUsize::new(1);
    let out = in_order_of_need(8, &[0, 1, 4, 2, 3], before, |i| {
        for b in before(i) {
            assert_ne!(done[b].load(Ordering::SeqCst), 0, "{b} is done before {i} starts");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        done[i].store(clock.fetch_add(1, Ordering::SeqCst), Ordering::SeqCst);
        Ok::<_, String>(i * 10)
    })
    .unwrap();
    assert_eq!(out, vec![Some(0), Some(10), Some(20), Some(30), Some(40)]);
}

#[test]
fn the_first_error_in_the_order_is_the_result() {
    // 4 fails as well, but it comes after 2 in the order
    let result = in_order_of_need(8, &[0, 1, 2, 3, 4], before, |i| match i {
        2 => Err("two"),
        4 => Err("four"),
        _ => Ok(i),
    });
    assert_eq!(result, Err("two"));
}

#[test]
fn what_comes_after_a_failed_item_is_not_done() {
    let ran = Mutex::new(Vec::new());
    let result = in_order_of_need(8, &[0, 1, 2, 3], before, |i| {
        ran.lock().unwrap().push(i);
        if i == 1 { Err(i) } else { Ok(i) }
    });
    assert_eq!(result, Err(1));
    let mut ran = ran.into_inner().unwrap();
    ran.sort();
    assert_eq!(ran, vec![0, 1], "2 and 3 wait for 1");
}

#[test]
fn on_one_thread_the_items_run_in_the_order() {
    let ran = Mutex::new(Vec::new());
    let order = [1, 4, 0, 2, 3];
    in_order_of_need(1, &order, before, |i| {
        ran.lock().unwrap().push(i);
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(ran.into_inner().unwrap(), order);
}

#[test]
fn on_one_thread_nothing_runs_after_an_error() {
    let ran = Mutex::new(Vec::new());
    let result = in_order_of_need(1, &[0, 4, 1, 2, 3], before, |i| {
        ran.lock().unwrap().push(i);
        if i == 4 { Err(i) } else { Ok(i) }
    });
    assert_eq!(result, Err(4));
    assert_eq!(ran.into_inner().unwrap(), vec![0, 4]);
}

#[test]
#[should_panic]
fn a_panic_reaches_the_caller() {
    let _ = in_order_of_need(8, &[0, 1, 2, 3, 4], before, |i| {
        assert_ne!(i, 1, "one");
        Ok::<_, ()>(i)
    });
}

#[test]
#[should_panic(expected = "comes before")]
fn an_item_before_another_must_come_earlier_in_the_order() {
    let _ = in_order_of_need(8, &[2, 0, 1], before, Ok::<_, ()>);
}
