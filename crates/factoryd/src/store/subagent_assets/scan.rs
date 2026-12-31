use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum MessageWrite {
    Replay,
    AttachNative,
    Insert,
}

/// A completed scan describes one observed prefix, not the lifetime of a
/// reusable native session. Appending invalidates its verification receipt.
pub(super) struct Scan {
    pub verified: bool,
    verify_only: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Receipt {
    Keep,
    Invalidate,
    Complete(bool),
}

impl Scan {
    pub fn receipt(&self, was_verified: bool, finished: bool) -> Receipt {
        if finished && !self.verify_only {
            Receipt::Complete(self.verified)
        } else if was_verified && !self.verified {
            Receipt::Invalidate
        } else {
            Receipt::Keep
        }
    }

    pub fn new(verified: bool, verify_only: bool) -> Result<Self> {
        if verify_only && !verified {
            return Err(StoreError::WorkState(
                "Subagent archive needs a complete scan before deletion verification",
            ));
        }
        Ok(Self {
            verified,
            verify_only,
        })
    }

    pub fn message(
        &mut self,
        previous: Option<Option<&str>>,
        digest: &str,
    ) -> Result<MessageWrite> {
        match previous {
            Some(Some(previous)) if previous == digest => Ok(MessageWrite::Replay),
            Some(None) if !self.verify_only => Ok(MessageWrite::AttachNative),
            Some(_) => Err(StoreError::WorkState("Subagent message differs from its archived content; native session retained")),
            None if self.verify_only => Err(StoreError::WorkState("Subagent gained messages after its scan; archive again before deletion verification")),
            None => {
                self.verified = false;
                Ok(MessageWrite::Insert)
            }
        }
    }

    pub fn finish(
        &mut self,
        archived: u64,
        observed: u64,
        attachments_complete: bool,
    ) -> Result<()> {
        if archived != observed {
            return Err(StoreError::WorkState(
                "Subagent message count differs from the scan; native session retained",
            ));
        }
        if self.verify_only && !attachments_complete {
            return Err(StoreError::Invalid(
                "Subagent attachment archive is incomplete",
            ));
        }
        self.verified = attachments_complete;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/subagent_scan.rs"]
mod tests;
