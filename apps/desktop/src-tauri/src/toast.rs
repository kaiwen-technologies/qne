//! Messages in Windows' own notification area. Windows shows them only for a program that it
//! knows, which is up to the installer (ADR-0015).

use std::{collections::VecDeque, sync::Mutex};

use tauri::{AppHandle, Manager as _};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager, ToastTemplateType},
    core::{HSTRING, h},
};

/// Clicks on older ones do nothing.
const KEPT: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub title: String,
    pub text: String,
}

impl Toast {
    /// Characters that XML does not know would make Windows refuse all of it.
    pub fn new(title: &str, text: &str) -> Self {
        let clean = |text: &str| {
            text.replace(
                |c: char| (c.is_control() && c != '\n') || matches!(c, '\u{fffe}' | '\u{ffff}'),
                " ",
            )
        };
        Self {
            title: clean(title),
            text: clean(text),
        }
    }

    /// The text never becomes markup.
    fn document(&self) -> windows::core::Result<XmlDocument> {
        let document =
            ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
        let places = document.GetElementsByTagName(h!("text"))?;
        for (place, text) in [&self.title, &self.text].into_iter().enumerate() {
            let text = document.CreateTextNode(&HSTRING::from(text))?;
            places.Item(place as u32)?.AppendChild(&text)?;
        }
        Ok(document)
    }
}

/// Shows messages for this app. A click brings its window to the front.
pub fn sender(app: AppHandle) -> impl Fn(Toast) + Send + Sync {
    // They have to live for as long as they can be clicked.
    let kept = Mutex::new(VecDeque::new());
    move |toast| match show(&app, &toast) {
        Ok(shown) => {
            let mut kept = kept
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if kept.len() == KEPT {
                kept.pop_front();
            }
            kept.push_back(shown);
        }
        // Without the text.
        Err(error) => eprintln!("Windows does not show a notification: {error}"),
    }
}

fn show(app: &AppHandle, toast: &Toast) -> windows::core::Result<ToastNotification> {
    let shown = ToastNotification::CreateToastNotification(&toast.document()?)?;
    let clicked = app.clone();
    shown.Activated(&TypedEventHandler::new(move |_, _| {
        if let Some(window) = clicked.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        Ok(())
    }))?;
    let id = HSTRING::from(app.config().identifier.as_str());
    ToastNotificationManager::CreateToastNotifierWithId(&id)?.Show(&shown)?;
    Ok(shown)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn text_of_a_module_is_never_markup() {
        let toast = Toast::new("<b>&", "a\0b\n</text><image src=\"x\"/>");
        let xml = toast
            .document()
            .unwrap()
            .GetXml()
            .unwrap()
            .to_string()
            .replace('\r', "");
        assert!(xml.contains("&lt;b&gt;&amp;"), "{xml}");
        assert!(xml.contains("a b\n&lt;/text&gt;&lt;image"), "{xml}");
        assert!(!xml.contains("<image"), "{xml}");
    }
}
