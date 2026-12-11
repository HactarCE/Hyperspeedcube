use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use super::*;

fn sleep_ms(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

#[track_caller]
fn assert_err_contains<T: CatalogObject>(result: &CatalogResult<T>, expected_substr: &str) {
    let error_string = result.as_ref().unwrap_err().to_string();
    assert!(
        error_string.contains(expected_substr),
        "expected error to contain:\n\n{expected_substr}\n\nactual error:\n\n{error_string}",
    )
}

#[derive(Debug, PartialEq, Eq)]
struct TestObj {
    id: CatalogId,
    data: usize,
}

impl TestObj {
    fn from_ctx(ctx: BuildCtx, data: usize) -> Self {
        Self {
            id: ctx.id().clone(),
            data,
        }
    }
    fn new(id: &str, data: usize) -> Result<Self> {
        Ok(Self {
            id: id.parse()?,
            data,
        })
    }
}

impl CatalogObject for TestObj {
    type MigrationData = ();

    fn catalog_type_name() -> &'static str {
        "testobj"
    }

    fn id(&self) -> &CatalogId {
        &self.id
    }
}

/// Second object type, for testing that different types may have the same ID.
#[derive(Debug, PartialEq, Eq)]
struct OtherObj {
    id: CatalogId,
}

impl CatalogObject for OtherObj {
    type MigrationData = ();

    fn catalog_type_name() -> &'static str {
        "otherobj"
    }

    fn id(&self) -> &CatalogId {
        &self.id
    }
}

#[test]
fn test_catalog_request() -> Result<()> {
    let catalog_builder = CatalogBuilder::new();

    let counter = Arc::new(AtomicUsize::new(0));
    let counter_ref = Arc::clone(&counter);

    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| {
            counter_ref.fetch_add(1, Relaxed);
            Ok(Arc::new(TestObj::from_ctx(ctx, 42)).into())
        },
    )))?;

    let catalog = catalog_builder.build()?;

    // Test arg parsing
    assert_err_contains(
        &catalog.build_blocking::<TestObj>(&"a(15)".parse()?),
        "error building testobj `a(15)`\n\
         caused by: testobj generator `a@1` requires 0 params; got 1",
    );
    assert_err_contains(
        &catalog.build_blocking::<TestObj>(&"a.bad_subset".parse()?),
        "error building testobj `a.bad_subset`\n\
         caused by: no subset \"bad_subset\"",
    );

    // Test caching
    let expected = Arc::new(TestObj::new("a@1", 42)?);
    assert_eq!(0, counter.load(Relaxed));
    assert_eq!(
        expected,
        catalog.build_blocking(&"a".parse()?).unwrap().object,
    );
    assert_eq!(1, counter.load(Relaxed));
    assert_eq!(
        expected,
        catalog.build_blocking(&"a".parse()?).unwrap().object,
    );
    assert_eq!(1, counter.load(Relaxed));

    Ok(())
}

#[test]
fn test_catalog_panic() -> Result<()> {
    let generator_runs = Arc::new(AtomicUsize::new(0));
    let generator_runs_ref = Arc::clone(&generator_runs);

    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::<TestObj>::new_constant(
        "a@1".parse()?,
        move |_ctx| {
            generator_runs_ref.fetch_add(1, Relaxed);
            panic!("generator panic");
        },
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant("b@1".parse()?, |ctx| {
        Ok(Arc::new(TestObj::from_ctx(ctx, 0)).into())
    })))?;
    catalog_builder.add_hook(Arc::new(CatalogHook::<TestObj> {
        id_pattern: "b@1".parse()?,
        priority: 0,
        callback: Box::new(|_obj, _wildcard_values| panic!("hook panic")),
    }))?;
    let catalog = catalog_builder.build()?;

    // A panicking generator fails the request instead of leaving it stuck.
    for _ in 0..2 {
        assert_err_contains(
            &catalog.build_blocking::<TestObj>(&"a".parse()?),
            "internal panic: generator panic",
        );
    }
    // The error is cached, so the generator does not run again.
    assert_eq!(1, generator_runs.load(Relaxed));

    // A panicking hook fails the request as well, even when the build runs on a
    // worker thread (the normal `Catalog::build()` path).
    assert_err_contains(
        &catalog.build::<TestObj>(&"b".parse()?).get_blocking(),
        "internal panic: hook panic",
    );

    Ok(())
}

#[test]
fn test_catalog_cancel_request() -> Result<()> {
    let allow_completion = Arc::new(AtomicBool::new(false));
    let allow_cancel = Arc::new(AtomicBool::new(true));
    let cancels = Arc::new(AtomicUsize::new(0));
    let completions = Arc::new(AtomicUsize::new(0));
    let allow_completion_ref = Arc::clone(&allow_completion);
    let allow_cancel_ref = Arc::clone(&allow_cancel);
    let cancels_ref = Arc::clone(&cancels);
    let completions_ref = Arc::clone(&completions);

    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| {
            while !allow_completion_ref.load(Relaxed) {
                if allow_cancel_ref.load(Relaxed) && ctx.is_canceled() {
                    cancels_ref.fetch_add(1, Relaxed);
                    ctx.cancel_if_unrequested()?;
                }
                sleep_ms(10);
            }
            completions_ref.fetch_add(1, Relaxed);
            Ok(Arc::new(TestObj::from_ctx(ctx, 10)).into())
        },
    )))?;
    let catalog = catalog_builder.build()?;

    let expected = Arc::new(TestObj::new("a@1", 10)?);
    assert_eq!(0, completions.load(Relaxed));

    let request1 = catalog.build::<TestObj>(&"a".parse()?);
    sleep_ms(20);
    assert_eq!(0, cancels.load(Relaxed));
    drop(request1);
    sleep_ms(50);
    assert_eq!(1, cancels.load(Relaxed));

    let request2 = catalog.build::<TestObj>(&"a".parse()?);
    let request3 = catalog.build::<TestObj>(&"a".parse()?);
    sleep_ms(20);
    drop(request2);
    sleep_ms(50);
    assert_eq!(1, cancels.load(Relaxed));

    allow_cancel.store(false, Relaxed);
    drop(request3);
    // request is canceled, even though the thread is still running
    sleep_ms(50);
    let request4 = catalog.build::<TestObj>(&"a".parse()?); // start a new request
    sleep_ms(50);
    allow_cancel.store(true, Relaxed);
    sleep_ms(50); // now the thread should have stopped
    assert_eq!(2, cancels.load(Relaxed));

    sleep_ms(50);
    allow_completion.store(true, Relaxed);
    sleep_ms(50);

    assert_eq!(expected, request4.get_blocking().unwrap().object);
    assert_eq!(2, cancels.load(Relaxed));
    assert_eq!(1, completions.load(Relaxed));

    Ok(())
}

#[test]
fn test_catalog_cancel_subrequest() -> Result<()> {
    let allow_completion = Arc::new(AtomicBool::new(false));
    let allow_cancel = Arc::new(AtomicBool::new(true));
    let cancels = Arc::new(AtomicUsize::new(0));
    let completions = Arc::new(AtomicUsize::new(0));
    let allow_completion_ref = Arc::clone(&allow_completion);
    let allow_cancel_ref = Arc::clone(&allow_cancel);
    let cancels_ref = Arc::clone(&cancels);
    let completions_ref = Arc::clone(&completions);

    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| {
            ctx.build_str_blocking::<TestObj>("b")
                .map_err(|e| eyre!("{e:#}"))
        },
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant(
        "b@1".parse()?,
        move |ctx| {
            while !allow_completion_ref.load(Relaxed) {
                if allow_cancel_ref.load(Relaxed) && ctx.is_canceled() {
                    cancels_ref.fetch_add(1, Relaxed);
                    ctx.cancel_if_unrequested()?;
                }
                sleep_ms(10);
            }
            completions_ref.fetch_add(1, Relaxed);
            Ok(Arc::new(TestObj::from_ctx(ctx, 1234)).into())
        },
    )))?;
    let catalog = catalog_builder.build()?;

    let expected = Arc::new(TestObj::new("b@1", 1234)?);
    assert_eq!(0, completions.load(Relaxed));

    let request_a1 = catalog.build::<TestObj>(&"a".parse()?);
    sleep_ms(50);
    assert_eq!(0, cancels.load(Relaxed));
    drop(request_a1); // cancel `a` and `b`
    sleep_ms(50);
    assert_eq!(1, cancels.load(Relaxed));

    let request_a2 = catalog.build::<TestObj>(&"a".parse()?);
    let request_b1 = catalog.build::<TestObj>(&"b".parse()?);
    drop(request_a2); // cancels `a` but *not* `b`
    sleep_ms(50);
    allow_completion.store(true, Relaxed);
    assert_eq!(expected, request_b1.get_blocking().unwrap().object);

    assert_eq!(
        expected,
        catalog.build_blocking(&"a".parse()?).unwrap().object,
    );

    assert_eq!(1, cancels.load(Relaxed));
    assert_eq!(1, completions.load(Relaxed));

    Ok(())
}

#[test]
fn test_catalog_cycle() -> Result<()> {
    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| ctx.build_str_blocking::<TestObj>("b"),
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant(
        "b@1".parse()?,
        move |ctx| ctx.build_str_blocking::<TestObj>("a"),
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant(
        "self@1".parse()?,
        move |ctx| ctx.build_str_blocking::<TestObj>("self@1"),
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant(
        "ok@1".parse()?,
        move |ctx| Ok(Arc::new(TestObj::from_ctx(ctx, 0)).into()),
    )))?;
    let catalog = catalog_builder.build()?;

    let result = catalog.build_blocking::<TestObj>(&"a".parse()?);
    assert_err_contains(&result, "subrequest cycle");
    assert_err_contains(&result, "a -> a@1 -> b -> b@1 -> a");

    // A generator requesting its own ID is a cycle too.
    let result = catalog.build_blocking::<TestObj>(&"self@1".parse()?);
    assert_err_contains(&result, "subrequest cycle");
    assert_err_contains(&result, "self@1 -> self@1");

    // The error is cached, and the cycle does not leave the catalog unusable.
    assert_err_contains(
        &catalog.build_blocking::<TestObj>(&"a".parse()?),
        "subrequest cycle",
    );
    assert_eq!(
        Arc::new(TestObj::new("ok@1", 0)?),
        catalog.build_blocking::<TestObj>(&"ok".parse()?)?.object,
    );

    Ok(())
}

#[test]
fn test_catalog_same_id_different_type() -> Result<()> {
    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| {
            // The same ID with a different type is a new object, not a cycle.
            let other = ctx.build_blocking::<OtherObj>(&"a".parse()?)?.object;
            assert_eq!("a@1", other.id.to_string());
            Ok(Arc::new(TestObj::from_ctx(ctx, 1)).into())
        },
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| {
            Ok(Arc::new(OtherObj {
                id: ctx.id().clone(),
            })
            .into())
        },
    )))?;
    let catalog = catalog_builder.build()?;

    let expected = Arc::new(TestObj::new("a@1", 1)?);
    assert_eq!(
        expected,
        catalog.build_blocking::<TestObj>(&"a".parse()?)?.object
    );
    let other = catalog.try_get::<OtherObj>(&"a".parse()?).unwrap()?.object;
    assert_eq!("a@1", other.id.to_string());

    Ok(())
}

#[test]
fn test_catalog_build_depth() -> Result<()> {
    // Chain of generators, each of which builds the next one.
    let n = crate::MAX_BUILD_DEPTH + 1;
    let catalog_builder = CatalogBuilder::new();
    for i in 0..n {
        let next = (i + 1 < n).then(|| format!("g{}@1", i + 1));
        catalog_builder.add(Arc::new(Generator::new_constant(
            format!("g{i}@1").parse()?,
            move |ctx| {
                if let Some(next) = &next {
                    ctx.build_str_blocking::<TestObj>(next)?;
                }
                Ok(Arc::new(TestObj::from_ctx(ctx, i)).into())
            },
        )))?;
    }
    let catalog = catalog_builder.build()?;

    assert_err_contains(
        &catalog.build_blocking::<TestObj>(&"g0@1".parse()?),
        "too many nested requests",
    );

    Ok(())
}

#[test]
fn test_catalog_build_depth_cached() -> Result<()> {
    let catalog_builder = CatalogBuilder::new();
    let n = crate::MAX_BUILD_DEPTH;
    for i in 0..n {
        // The last generator requests an object that has already been built.
        let next = if i + 1 < n {
            format!("g{}@1", i + 1)
        } else {
            "cached@1".to_string()
        };
        catalog_builder.add(Arc::new(Generator::new_constant(
            format!("g{i}@1").parse()?,
            move |ctx| {
                ctx.build_str_blocking::<TestObj>(&next)?;
                Ok(Arc::new(TestObj::from_ctx(ctx, i)).into())
            },
        )))?;
    }
    catalog_builder.add(Arc::new(Generator::new_constant(
        "cached@1".parse()?,
        move |ctx| Ok(Arc::new(TestObj::from_ctx(ctx, 0)).into()),
    )))?;
    let catalog = catalog_builder.build()?;

    // Build the cached object first, then build a chain at the maximum depth
    // that requests it.
    let expected = Arc::new(TestObj::new("cached@1", 0)?);
    assert_eq!(
        expected,
        catalog
            .build_blocking::<TestObj>(&"cached@1".parse()?)?
            .object,
    );
    assert_eq!(
        Some(0),
        catalog
            .build_blocking::<TestObj>(&"g0@1".parse()?)
            .ok()
            .map(|obj| obj.object.data),
    );

    Ok(())
}

#[test]
fn test_catalog_build_depth_waiting() -> Result<()> {
    let allow_completion = Arc::new(AtomicBool::new(false));
    let allow_completion_ref = Arc::clone(&allow_completion);

    let n = crate::MAX_BUILD_DEPTH;
    let catalog_builder = CatalogBuilder::new();
    for i in 0..n {
        // The last generator requests an object that is being built elsewhere.
        let next = if i + 1 < n {
            format!("g{}@1", i + 1)
        } else {
            "slow@1".to_string()
        };
        catalog_builder.add(Arc::new(Generator::new_constant(
            format!("g{i}@1").parse()?,
            move |ctx| {
                ctx.build_str_blocking::<TestObj>(&next)?;
                Ok(Arc::new(TestObj::from_ctx(ctx, i)).into())
            },
        )))?;
    }
    catalog_builder.add(Arc::new(Generator::new_constant(
        "slow@1".parse()?,
        move |ctx| {
            while !allow_completion_ref.load(Relaxed) {
                sleep_ms(5);
            }
            Ok(Arc::new(TestObj::from_ctx(ctx, 99)).into())
        },
    )))?;
    let catalog = catalog_builder.build()?;

    // Start building `slow` on another thread so that it is in progress (not
    // cached) when the chain reaches it.
    let slow_request = catalog.build::<TestObj>(&"slow".parse()?);
    sleep_ms(50);
    assert!(catalog.try_get::<TestObj>(&"slow".parse()?).is_none());

    // A chain at the maximum depth may still wait for an object that is already
    // being built, which does not deepen the build.
    let (tx, rx) = std::sync::mpsc::channel();
    let catalog2 = catalog.clone();
    std::thread::spawn(move || {
        let result = catalog2.build_blocking::<TestObj>(&"g0@1".parse().unwrap());
        let _ = tx.send(result);
    });
    match rx.recv_timeout(std::time::Duration::from_millis(100)) {
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        other => panic!("expected the chain to wait, got {other:?}"),
    }

    // Polling an in-progress build walks its whole subrequest chain, which must
    // terminate even at maximum depth.
    let polled = catalog
        .try_get_request::<TestObj>(&"g0@1".parse()?)
        .expect("request should exist");
    assert!(matches!(polled.get(), CatalogRequestStatus::InProgress(_)));
    drop(polled);

    allow_completion.store(true, Relaxed);
    match rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(Ok(obj)) => assert_eq!(0, obj.object.data),
        Ok(Err(e)) => panic!("chain failed: {e}"),
        Err(e) => panic!("chain did not finish: {e:?}"),
    }
    drop(slow_request);

    Ok(())
}

#[test]
fn test_catalog_cycle_at_max_depth() -> Result<()> {
    let n = crate::MAX_BUILD_DEPTH;
    let catalog_builder = CatalogBuilder::new();
    for i in 0..n {
        let next = if i + 1 < n {
            format!("g{}@1", i + 1)
        } else {
            "g0@1".to_string()
        };
        catalog_builder.add(Arc::new(Generator::new_constant(
            format!("g{i}@1").parse()?,
            move |ctx| {
                ctx.build_str_blocking::<TestObj>(&next)?;
                Ok(Arc::new(TestObj::from_ctx(ctx, i)).into())
            },
        )))?;
    }
    let catalog = catalog_builder.build()?;

    // A cycle whose chain is exactly as long as a legitimate chain must still
    // be reported as a cycle, not as excessive depth.
    let result = catalog.build_blocking::<TestObj>(&"g0@1".parse()?);
    assert_err_contains(&result, "subrequest cycle");
    assert_err_contains(&result, "g15@1 -> g0@1");

    Ok(())
}

#[test]
fn test_catalog_cancel_stops_waiting_for_subrequest() -> Result<()> {
    let allow_completion = Arc::new(AtomicBool::new(false));
    let returned = Arc::new(AtomicBool::new(false));
    let allow_completion_ref = Arc::clone(&allow_completion);
    let returned_ref = Arc::clone(&returned);

    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::new_constant(
        "a@1".parse()?,
        move |ctx| {
            // The error is irrelevant: the point is that this returns promptly.
            let _ = ctx.build_str_blocking::<TestObj>("b");
            returned_ref.store(true, Relaxed);
            Ok(Arc::new(TestObj::from_ctx(ctx, 1)).into())
        },
    )))?;
    catalog_builder.add(Arc::new(Generator::new_constant(
        "b@1".parse()?,
        move |ctx| {
            while !allow_completion_ref.load(Relaxed) {
                ctx.cancel_if_unrequested()?;
                sleep_ms(10);
            }
            Ok(Arc::new(TestObj::from_ctx(ctx, 2)).into())
        },
    )))?;
    let catalog = catalog_builder.build()?;

    // Keep `b` requested, so that it keeps building after `a` is canceled.
    let b_request = catalog.build::<TestObj>(&"b".parse()?);
    sleep_ms(50);
    let a_request = catalog.build::<TestObj>(&"a".parse()?);
    sleep_ms(50);
    assert!(!returned.load(Relaxed), "`a` should be waiting for `b`");

    // Cancel `a`; `b` is still wanted, so this must not wait for `b`.
    drop(a_request);
    for _ in 0..50 {
        if returned.load(Relaxed) {
            break;
        }
        sleep_ms(10);
    }
    assert!(returned.load(Relaxed), "`a` did not stop waiting for `b`");

    // Clean up.
    allow_completion.store(true, Relaxed);
    drop(b_request);
    sleep_ms(50);

    Ok(())
}

#[test]
fn test_catalog_error_task_stack() -> Result<()> {
    let catalog_builder = CatalogBuilder::new();
    catalog_builder.add(Arc::new(Generator::<TestObj>::new_constant(
        "a@1".parse()?,
        move |_ctx| bail!("generator failed"),
    )))?;
    let catalog = catalog_builder.build()?;

    let error_string = catalog
        .build_blocking::<TestObj>(&"a@1".parse()?)
        .unwrap_err()
        .to_string();
    assert!(
        error_string.contains("while generating testobj `a@1`"),
        "actual error: {error_string:?}",
    );
    assert!(
        error_string.contains("generator failed"),
        "actual error: {error_string:?}",
    );

    Ok(())
}
