// SPDX-License-Identifier: GPL-3.0-or-later
//! A host can cancel planning without borrowing the document. Only the
//! document thread may cross the publication boundary. No token is decoded
//! from a recipe or handed to a guest.
use super::{fail, Result};
use std::sync::atomic::{AtomicU8, Ordering};

const OPEN: u8 = 0;
const CANCELLED: u8 = 1;
const PUBLISHING: u8 = 2;

/// One invocation, including all its plugin reads and at most one write.
#[derive(Default)]
pub struct RequestControl(AtomicU8);

impl RequestControl {
    /// A late cancellation must never hide a committed result from the host.
    pub fn cancel(&self) -> bool {
        self.0
            .compare_exchange(OPEN, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == CANCELLED
    }

    /// A transport failure beyond this point has an unknown outcome.
    /// This does not prove that a commit succeeded.
    pub fn publication_started(&self) -> bool {
        self.0.load(Ordering::Acquire) == PUBLISHING
    }

    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            fail("cancelled", "The host cancelled this operation.")
        } else {
            Ok(())
        }
    }

    /// The remote document owns publication after a write leaves this
    /// process. A keyed query still requires a write grant, but probing
    /// the receipt must not consume the final write of the invocation.
    pub fn before_forward(&self, action: formo_api::Action) -> Result<()> {
        use formo_api::Action;
        match action {
            Action::Apply | Action::Undo | Action::Redo => self.begin_commit(),
            Action::Query | Action::Validate | Action::Preview => self.check(),
        }
    }

    /// Use this immediately before a non-interruptible side effect such as
    /// publishing a file or forwarding a write to an external document.
    pub fn begin_commit(&self) -> Result<()> {
        match self
            .0
            .compare_exchange(OPEN, PUBLISHING, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => Ok(()),
            Err(CANCELLED) => self.check(),
            Err(_) => fail(
                "invalid_request",
                "This invocation already attempted a write.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use formo_api::{Action, Request};

    #[test]
    fn probing_a_receipt_preserves_cancellation_and_one_remote_publication() {
        let mut request = Request::new(Action::Query);
        request.operation_id = Some("0".repeat(32));
        assert!(request.requires_write_grant());
        for write in [Action::Apply, Action::Undo, Action::Redo] {
            let control = RequestControl::default();
            for read in [
                request.action,
                Action::Validate,
                Action::Preview,
                request.action,
            ] {
                control.before_forward(read).unwrap();
            }
            assert!(!control.publication_started());
            control.before_forward(write).unwrap();
            assert!(control.publication_started());
            assert!(!control.cancel());
            assert_eq!(
                control.before_forward(write).unwrap_err().code,
                "invalid_request"
            );
            let aborted = RequestControl::default();
            aborted.before_forward(request.action).unwrap();
            assert!(aborted.cancel());
            assert_eq!(aborted.before_forward(write).unwrap_err().code, "cancelled");
        }
    }
}
