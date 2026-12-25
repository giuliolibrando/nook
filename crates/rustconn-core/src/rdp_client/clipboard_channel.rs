//! The clipboard channel of an RDP session, as servers in the wild use it.

use std::borrow::Cow;
use std::ops::{Deref, DerefMut};

use ironrdp_cliprdr::CliprdrClient;
use ironrdp_core::impl_as_any;
use ironrdp_pdu::PduResult;
use ironrdp_pdu::gcc::ChannelName;
use ironrdp_svc::{SvcClientProcessor, SvcMessage, SvcProcessor, SvcProcessorMessages};

const CB_FILECONTENTS_REQUEST: u16 = 0x0008;
const CB_LOCK_CLIPDATA: u16 = 0x000A;
/// `msgType`, `msgFlags` and `dataLen`.
const HEADER: usize = 8;
/// What a file contents request holds before its optional `clipDataId`.
const REQUEST: u32 = 24;
const LOCK_ID: u32 = 4;

/// [`CliprdrClient`] that also serves files to xrdp.
///
/// xrdp ends every file contents request with a `clipDataId` of 0, though it never locks the
/// clipboard. `IronRDP` takes it for a lock that it does not know and refuses, so files pasted in
/// such a session came out unreadable. The number is dropped as long as the server has locked
/// nothing; after that it means what the specification says.
#[derive(Debug)]
pub(super) struct ClipboardChannel {
    inner: CliprdrClient,
    server_locks: bool,
}

impl_as_any!(ClipboardChannel);

impl ClipboardChannel {
    /// Wraps the channel.
    #[must_use]
    pub(super) const fn new(inner: CliprdrClient) -> Self {
        Self {
            inner,
            server_locks: false,
        }
    }

    fn without_stray_lock<'a>(&mut self, payload: &'a [u8]) -> Cow<'a, [u8]> {
        let Some((header, body)) = payload.split_first_chunk::<HEADER>() else {
            return Cow::Borrowed(payload);
        };
        let kind = u16::from_le_bytes([header[0], header[1]]);
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        self.server_locks |= kind == CB_LOCK_CLIPDATA;
        if self.server_locks
            || kind != CB_FILECONTENTS_REQUEST
            || length != REQUEST + LOCK_ID
            || body.len() < (REQUEST + LOCK_ID) as usize
        {
            return Cow::Borrowed(payload);
        }
        let mut request = payload[..HEADER + REQUEST as usize].to_vec();
        request[4..HEADER].copy_from_slice(&REQUEST.to_le_bytes());
        Cow::Owned(request)
    }
}

impl Deref for ClipboardChannel {
    type Target = CliprdrClient;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for ClipboardChannel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl SvcProcessor for ClipboardChannel {
    fn channel_name(&self) -> ChannelName {
        self.inner.channel_name()
    }

    fn start(&mut self) -> PduResult<Vec<SvcMessage>> {
        self.inner.start()
    }

    fn process(&mut self, payload: &[u8]) -> PduResult<Vec<SvcMessage>> {
        let payload = self.without_stray_lock(payload);
        self.inner.process(&payload)
    }
}

impl SvcClientProcessor for ClipboardChannel {}

/// Messages of the wrapped channel, to send on this one.
pub(super) fn on_channel(
    messages: SvcProcessorMessages<CliprdrClient>,
) -> SvcProcessorMessages<ClipboardChannel> {
    SvcProcessorMessages::new(messages.into())
}

#[cfg(test)]
mod tests {
    use super::super::clipboard::RustConnClipboardBackend;
    use super::*;

    fn channel() -> ClipboardChannel {
        let (tx, _) = std::sync::mpsc::channel();
        ClipboardChannel::new(ironrdp_cliprdr::Cliprdr::new(Box::new(
            RustConnClipboardBackend::new(tx),
        )))
    }

    /// As xrdp sends it.
    fn request() -> Vec<u8> {
        let mut request = vec![8, 0, 0, 0, 28, 0, 0, 0];
        request.extend([7; 24]);
        request.extend([0; 4]);
        request
    }

    #[test]
    fn a_lock_number_without_locks_is_dropped() {
        let mut channel = channel();
        let fixed = channel.without_stray_lock(&request()).into_owned();
        assert_eq!(fixed[..8], [8, 0, 0, 0, 24, 0, 0, 0]);
        assert_eq!(fixed[8..], [7; 24]);
    }

    #[test]
    fn the_lock_number_of_a_server_that_locks_is_kept() {
        let mut channel = channel();
        channel.without_stray_lock(&[10, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(*channel.without_stray_lock(&request()), request());
    }

    #[test]
    fn other_messages_stay_as_they_are() {
        let mut channel = channel();
        for message in [&[][..], &[8], &[8, 0, 0, 0, 28, 0, 0, 0], &request()[..32]] {
            assert_eq!(*channel.without_stray_lock(message), *message);
        }
    }
}
