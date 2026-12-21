// SPDX-License-Identifier: GPL-3.0-or-later
//! Cooperative checkpoints on import-free WASM exports. Only the host
//! supplies the check. Suspended instructions resume in the same store.
use super::{call_failed, exhausted, invalid, Failure, Store, StoreLimits, TypedFunc};
use wasmi::{errors::ErrorKind, TypedResumableCall, WasmParams, WasmResults};

/// Limit the frequency of host checks without increasing a call's fuel.
/// One indivisible Wasmi operation may require more than a single slice.
const SLICE: u64 = 250_000;

pub(super) fn call<P: WasmParams + Copy, R: WasmResults>(
    function: &TypedFunc<P, R>,
    store: &mut Store<StoreLimits>,
    params: P,
    check: &dyn Fn() -> Result<(), Failure>,
) -> Result<R, Failure> {
    let available = store.get_fuel().map_err(|_| invalid())?;
    let mut reserve = available;
    let mut state = loop {
        check()?;
        reserve = reserve.saturating_sub(SLICE);
        let offered = available - reserve;
        store.set_fuel(offered).map_err(|_| invalid())?;
        match function.call_resumable(&mut *store, params) {
            Ok(state) => break state,
            // Wasmi 2 can reject lazy translation of the root export
            // before it enters the function or creates a resumable stack.
            // Only retry that case, with the entire offer still unspent.
            Err(error)
                if matches!(error.kind(), ErrorKind::ResumableOutOfFuel(_))
                    && reserve != 0
                    && store.get_fuel().ok() == Some(offered) => {}
            Err(error) => return Err(call_failed(error)),
        }
    };
    loop {
        match state {
            TypedResumableCall::Finished(result) => {
                let remaining = store.get_fuel().map_err(|_| invalid())?;
                store.set_fuel(remaining + reserve).map_err(|_| invalid())?;
                check()?;
                return Ok(result);
            }
            TypedResumableCall::OutOfFuel(paused) => {
                check()?;
                if reserve == 0 {
                    return Err(exhausted());
                }
                // Preserve unspent fuel. The instruction that paused has
                // not been charged and may require a large block or copy.
                let add = reserve.min(SLICE.max(paused.required_fuel()));
                reserve -= add;
                let left = store.get_fuel().map_err(|_| invalid())?;
                store.set_fuel(left + add).map_err(|_| invalid())?;
                state = paused.resume(&mut *store).map_err(call_failed)?;
            }
            // Guests cannot import host functions or resume a host trap.
            TypedResumableCall::HostTrap(_) => return Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use wasmi::{Config, Engine, Linker, Module};

    // A dependency-free, import-free module. Its sole export counts n
    // down to zero in a loop. The host can compare exact fuel accounting
    // with an ordinary Wasmi call, independently of the guest compiler.
    const COUNT: &[u8] = b"\0asm\x01\0\0\0\
        \x01\x06\x01\x60\x01\x7f\x01\x7f\
        \x03\x02\x01\0\x07\x09\x01\x05count\0\0\
        \x0a\x12\x01\x10\0\x03\x40\x20\0\x41\x01\x6b\x22\0\x0d\0\x0b\x20\0\x0b";

    fn setup() -> (Store<StoreLimits>, TypedFunc<u32, u32>) {
        module_with(COUNT)
    }

    fn module_with(bytes: &[u8]) -> (Store<StoreLimits>, TypedFunc<u32, u32>) {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let mut store = Store::new(&engine, StoreLimits::default());
        store.set_fuel(1_000).unwrap();
        let module = Module::new(&engine, bytes).unwrap();
        let instance = Linker::new(&engine)
            .instantiate_and_start(&mut store, &module)
            .unwrap();
        let counter = instance.get_typed_func(&store, "count").unwrap();
        (store, counter)
    }

    #[test]
    fn resumption_spends_exactly_the_same_fuel_as_a_single_call() {
        let (mut store, counter) = setup();
        let budget = 20_000_000;
        // Wasmi charges lazy translation once per engine. Compare two
        // fresh engines first, then compare warm calls on the same store.
        let (mut cold, reference) = setup();
        cold.set_fuel(budget).unwrap();
        store.set_fuel(budget).unwrap();
        assert_eq!(reference.call(&mut cold, 1).unwrap(), 0);
        assert_eq!(call(&counter, &mut store, 1, &|| Ok(())).unwrap(), 0);
        assert_eq!(store.get_fuel().unwrap(), cold.get_fuel().unwrap());
        for n in [1, 10_000, 1_000_000] {
            store.set_fuel(budget).unwrap();
            assert_eq!(counter.call(&mut store, n).unwrap(), 0);
            let spent = budget - store.get_fuel().unwrap();
            for allowance in [spent, spent + 1, budget] {
                store.set_fuel(allowance).unwrap();
                let checks = Cell::new(0);
                assert_eq!(
                    call(&counter, &mut store, n, &|| {
                        checks.set(checks.get() + 1);
                        Ok(())
                    })
                    .unwrap(),
                    0
                );
                assert_eq!(store.get_fuel().unwrap(), allowance - spent);
                if n == 1_000_000 {
                    assert!(checks.get() > 3);
                }
            }
            for too_little in [0, spent - 1] {
                store.set_fuel(too_little).unwrap();
                assert_eq!(
                    call(&counter, &mut store, n, &|| Ok(())).unwrap_err().code,
                    "plugin_budget"
                );
            }
        }
    }

    #[test]
    fn cold_export_larger_than_a_slice_preserves_the_full_budget() {
        // Insert 40,000 nops just after the local declarations. Translation
        // of the entry function alone costs more than a single slice.
        let (header, body) = COUNT.split_at(COUNT.len() - 19);
        let mut bytes = header.to_vec();
        bytes.extend(b"\xd4\xb8\x02\x01\xd0\xb8\x02\0");
        bytes.extend(std::iter::repeat_n(0x01, 40_000));
        bytes.extend(&body[4..]);
        let budget = 4 * SLICE;
        let (mut cold, reference) = module_with(&bytes);
        cold.set_fuel(budget).unwrap();
        assert_eq!(reference.call(&mut cold, 1).unwrap(), 0);
        let spent = budget - cold.get_fuel().unwrap();
        assert!(spent > SLICE);
        let (mut store, func) = module_with(&bytes);
        store.set_fuel(spent).unwrap();
        assert_eq!(call(&func, &mut store, 1, &|| Ok(())).unwrap(), 0);
        assert_eq!(store.get_fuel().unwrap(), 0);
        let (mut short, func) = module_with(&bytes);
        short.set_fuel(spent - 1).unwrap();
        assert_eq!(
            call(&func, &mut short, 1, &|| Ok(())).unwrap_err().code,
            "plugin_budget"
        );
    }

    #[test]
    fn cancellation_stops_while_running_before_the_budget_is_exhausted() {
        let (mut store, counter) = setup();
        store.set_fuel(20_000_000).unwrap();
        let polls = Cell::new(0);
        let stop = crate::Cancellation::default();
        let result = call(&counter, &mut store, 1_000_000, &|| {
            polls.set(polls.get() + 1);
            if polls.get() == 3 {
                stop.cancel();
            }
            stop.check()
        });
        assert_eq!(result.unwrap_err().code, "cancelled");
        assert_eq!(polls.get(), 3);
        // A later invocation starts in a new stack and cannot resume the old call.
        store.set_fuel(SLICE).unwrap();
        assert_eq!(call(&counter, &mut store, 5, &|| Ok(())).unwrap(), 0);
    }
}
