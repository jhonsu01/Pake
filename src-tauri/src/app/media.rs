//! Camera and microphone support for Linux (WebKitGTK).
//!
//! WebKitGTK ships with `enable-media-stream` off and wry never turns it on, so
//! `navigator.mediaDevices.getUserMedia` is missing entirely on Linux. Sites do
//! not see a denied permission, they see a browser with no capture support at
//! all, and report "no devices found" instead of prompting.
//!
//! Enabling the setting is only half of it: WebKitGTK denies every permission
//! request that nobody answers, and wry connects no handler, so the webview
//! must also respond to `permission-request`.
//!
//! Capture is granted only while the webview sits on the packaged site's own
//! host, so a redirect elsewhere cannot reach the camera.

use webkit2gtk::glib::object::Cast;
use webkit2gtk::{
    DeviceInfoPermissionRequest, PermissionRequestExt, SettingsExt, UserMediaPermissionRequest,
    WebViewExt,
};

fn hosts_match(allowed_host: &str, current_host: &str) -> bool {
    allowed_host
        .trim_end_matches('.')
        .eq_ignore_ascii_case(current_host.trim_end_matches('.'))
}

fn is_on_allowed_host(uri: Option<String>, allowed_host: &str) -> bool {
    uri.as_deref()
        .and_then(|uri| tauri::Url::parse(uri).ok())
        .and_then(|url| url.host_str().map(|host| hosts_match(allowed_host, host)))
        .unwrap_or(false)
}

/// Turn on media capture for the packaged site and answer its permission prompts.
pub fn enable_media_capture(webview: &tauri::webview::PlatformWebview, allowed_host: String) {
    let gtk_webview = webview.inner();

    let Some(settings) = gtk_webview.settings() else {
        eprintln!("[Pake] WebKitGTK settings unavailable; camera and microphone stay off.");
        return;
    };
    // getUserMedia and enumerateDevices.
    settings.set_enable_media_stream(true);
    // Conferencing sites feed remote video through MediaSource.
    settings.set_enable_mediasource(true);
    settings.set_enable_encrypted_media(true);
    settings.set_enable_media(true);

    gtk_webview.connect_permission_request(move |webview, request| {
        let wants_capture = request.downcast_ref::<UserMediaPermissionRequest>().is_some();
        let wants_device_list = request
            .downcast_ref::<DeviceInfoPermissionRequest>()
            .is_some();
        if !wants_capture && !wants_device_list {
            // Geolocation, pointer lock and the rest keep WebKit's default deny.
            return false;
        }

        if is_on_allowed_host(webview.uri().map(|uri| uri.to_string()), &allowed_host) {
            request.allow();
        } else {
            request.deny();
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::{hosts_match, is_on_allowed_host};

    #[test]
    fn matches_hosts_case_insensitively() {
        assert!(hosts_match("MEET.GOOGLE.COM", "meet.google.com"));
        assert!(hosts_match("meet.google.com.", "meet.google.com"));
        assert!(!hosts_match("meet.google.com", "evil.example.com"));
    }

    #[test]
    fn grants_capture_only_on_the_packaged_host() {
        assert!(is_on_allowed_host(
            Some("https://meet.google.com/abc-defg-hij".to_string()),
            "meet.google.com"
        ));
        assert!(!is_on_allowed_host(
            Some("https://evil.example.com/".to_string()),
            "meet.google.com"
        ));
    }

    #[test]
    fn denies_capture_without_a_usable_uri() {
        assert!(!is_on_allowed_host(None, "meet.google.com"));
        assert!(!is_on_allowed_host(
            Some("about:blank".to_string()),
            "meet.google.com"
        ));
    }
}
