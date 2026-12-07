//! Why the OS is asking Sanctum to quit (Mac support, Slice 0, 2026-12-06). A Mac sends the same
//! quit Apple event for Dock › Quit as for logging out, restarting and shutting down; the event's
//! reason ('why?') tells them apart. A seal refuses the first, never the others: refusing a log
//! out leaves "Sanctum interrupted log out" on screen.
//!
//! Kept free of crate dependencies so scripts/mac-check can type-check it for macOS.

/// Who or what asked Sanctum to quit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum QuitReason {
    /// The person: Cmd+Q, Dock › Quit, or no reason given.
    User,
    LogOut,
    Restart,
    ShutDown,
}

/// The quit event's reason code (kAEQuitReason's value) as a QuitReason. No code, or one this
/// doesn't know, is the person.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn reason_from_code(code: Option<u32>) -> QuitReason {
    const fn four(c: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*c)
    }
    match code {
        Some(c) if c == four(b"logo") || c == four(b"rlgo") => QuitReason::LogOut,
        Some(c) if c == four(b"rrst") || c == four(b"rest") => QuitReason::Restart,
        Some(c) if c == four(b"rsdn") || c == four(b"shut") => QuitReason::ShutDown,
        _ => QuitReason::User,
    }
}

/// The reason on the Apple event being handled now, if there is one.
#[cfg(target_os = "macos")]
pub fn current() -> QuitReason {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
    const KAE_QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");
    // objc2-foundation gates attributeDescriptorForKeyword behind CoreServices; the selector
    // takes a plain four-char code, so it's sent directly.
    #[allow(unused_unsafe)]
    let code = unsafe {
        NSAppleEventManager::sharedAppleEventManager().currentAppleEvent().and_then(|e| {
            let d: Option<Retained<NSAppleEventDescriptor>> = msg_send![&*e, attributeDescriptorForKeyword: KAE_QUIT_REASON];
            d.map(|d| d.enumCodeValue())
        })
    };
    reason_from_code(code)
}

/// Windows has no quit Apple event; its shutdown is handled by the session ending.
#[cfg(not(target_os = "macos"))]
pub fn current() -> QuitReason {
    QuitReason::User
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn four(c: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*c)
    }

    #[test]
    fn the_quit_reason_codes_map_to_reasons() {
        assert_eq!(reason_from_code(None), QuitReason::User);
        assert_eq!(reason_from_code(Some(four(b"logo"))), QuitReason::LogOut);
        assert_eq!(reason_from_code(Some(four(b"rlgo"))), QuitReason::LogOut);
        assert_eq!(reason_from_code(Some(four(b"rrst"))), QuitReason::Restart);
        assert_eq!(reason_from_code(Some(four(b"rest"))), QuitReason::Restart);
        assert_eq!(reason_from_code(Some(four(b"rsdn"))), QuitReason::ShutDown);
        assert_eq!(reason_from_code(Some(four(b"shut"))), QuitReason::ShutDown);
        // Unknown codes, and the byte order flipped, are the person.
        assert_eq!(reason_from_code(Some(four(b"quia"))), QuitReason::User);
        assert_eq!(reason_from_code(Some(u32::from_le_bytes(*b"shut"))), QuitReason::User);
        assert_eq!(reason_from_code(Some(0)), QuitReason::User);
    }
}
