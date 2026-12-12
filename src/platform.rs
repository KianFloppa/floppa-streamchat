//! Small Windows-only helpers.

/// Play the Windows "new message" notification sound.
pub fn play_highlight_sound() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
        let name: Vec<u16> = "Notification.IM\0".encode_utf16().collect();
        unsafe {
            PlaySoundW(name.as_ptr(), std::ptr::null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
        }
    }
}
