//! The question a change or a send puts to the person: a message box in Office's own process, answered Yes or No.
//!
//! The box is shown from a thread of its own, which Office's windows do not wait on, and is closed with a No when nobody answers
//! within [`ASK_WAIT`], so a call that nobody is there to allow ends instead of leaving a box on a screen.

#![allow(unsafe_code)]

use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING, MB_SETFOREGROUND,
    MB_TOPMOST, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

use crate::text::{Language, Said, Text};
use crate::tools::serve::{Asker, Question};

/// How long the person has to answer.
pub const ASK_WAIT: Duration = Duration::from_secs(120);

/// Asks with a message box.
#[derive(Clone, Copy, Debug, Default)]
pub struct DialogAsker;

/// The words of the box in `language`: who asks, what for, and what happens on Yes.
#[must_use]
pub fn words(question: &Question, language: Language) -> String {
    Text::Asks {
        agent: question.agent.clone(),
        whence: Said::new(&question.whence, &question.whence_es),
        tool: question.tool.clone(),
        summary: Said::new(&question.summary, &question.summary_es),
        send: question.send,
    }
    .say(language)
}

/// Closes the windows of `thread`: the message box that is waiting there.
fn close_windows_of(thread: u32) {
    unsafe extern "system" fn close(window: HWND, _: LPARAM) -> BOOL {
        // SAFETY: a window of the thread being enumerated; a failed post only means it is already gone.
        unsafe {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        TRUE
    }
    // SAFETY: the callback takes no state; the thread id is one this process made.
    unsafe {
        let _ = EnumThreadWindows(thread, Some(close), LPARAM(0));
    }
}

impl Asker for DialogAsker {
    fn ask(&self, question: &Question) -> bool {
        let text = HSTRING::from(words(question, Language::current()));
        let caption = HSTRING::from(crate::brand::NAME);
        let style: MESSAGEBOX_STYLE = MB_YESNO
            | MB_DEFBUTTON2
            | MB_TOPMOST
            | MB_SETFOREGROUND
            | if question.send {
                MB_ICONWARNING
            } else {
                MB_ICONQUESTION
            };
        let (thread_tx, thread_rx) = mpsc::channel();
        let (answer_tx, answer_rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("canoa-office-ask".to_owned())
            .spawn(move || {
                // SAFETY: the current thread's id.
                let _ = thread_tx.send(unsafe { GetCurrentThreadId() });
                // SAFETY: both strings outlive the call; no owner window, so the box is the thread's own.
                let pressed = unsafe {
                    MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), style)
                };
                let _ = answer_tx.send(pressed == IDYES);
            });
        if spawned.is_err() {
            return false;
        }
        let thread = thread_rx.recv().ok();
        match answer_rx.recv_timeout(ASK_WAIT) {
            Ok(allowed) => allowed,
            Err(_) => {
                if let Some(thread) = thread {
                    close_windows_of(thread);
                }
                false
            }
        }
    }
}
