//! Camera and microphone support for Linux (WebKitGTK).
//!
//! WebKitGTK ships with `enable-media-stream` off and wry never turns it on, so
//! `navigator.mediaDevices` is missing entirely on Linux. Sites do not see a
//! denied permission, they see a browser with no capture support, and report
//! "no devices found" instead of prompting.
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

/// A document that already built its JS context without media support keeps a
/// `navigator` with no `mediaDevices`, and sites cache that first answer. Only
/// a reload re-exposes the API.
fn needs_reload_to_expose_api(had_media_stream: bool, uri: Option<&str>) -> bool {
    if had_media_stream {
        return false;
    }
    uri.map(|uri| !uri.is_empty() && uri != "about:blank")
        .unwrap_or(false)
}

/// Turn on media capture for the packaged site and answer its permission prompts.
pub fn enable_media_capture(webview: &tauri::webview::PlatformWebview, allowed_host: String) {
    let gtk_webview = webview.inner();

    let Some(settings) = gtk_webview.settings() else {
        eprintln!("[Pake] WebKitGTK settings unavailable; camera and microphone stay off.");
        return;
    };

    let had_media_stream = settings.enables_media_stream();
    // getUserMedia and enumerateDevices.
    settings.set_enable_media_stream(true);
    // Conferencing sites feed remote video through MediaSource.
    settings.set_enable_mediasource(true);
    settings.set_enable_encrypted_media(true);
    settings.set_enable_media(true);
    eprintln!(
        "[Pake] Media capture enabled for {allowed_host} (was {}).",
        if had_media_stream { "on" } else { "off" }
    );

    gtk_webview.connect_permission_request(move |webview, request| {
        let wants_capture = request.downcast_ref::<UserMediaPermissionRequest>().is_some();
        let wants_device_list = request
            .downcast_ref::<DeviceInfoPermissionRequest>()
            .is_some();
        if !wants_capture && !wants_device_list {
            // Geolocation, pointer lock and the rest keep WebKit's default deny.
            return false;
        }

        let uri = webview.uri().map(|uri| uri.to_string());
        let granted = is_on_allowed_host(uri.clone(), &allowed_host);
        eprintln!(
            "[Pake] {} request from {} -> {}",
            if wants_capture { "Capture" } else { "Device list" },
            uri.as_deref().unwrap_or("<no uri>"),
            if granted { "allowed" } else { "denied" }
        );
        if granted {
            request.allow();
        } else {
            request.deny();
        }
        true
    });

    let uri = gtk_webview.uri().map(|uri| uri.to_string());
    if needs_reload_to_expose_api(had_media_stream, uri.as_deref()) {
        eprintln!("[Pake] Reloading so the page picks up media support.");
        gtk_webview.reload();
    }
}

#[cfg(test)]
mod tests {
    use super::{hosts_match, is_on_allowed_host, needs_reload_to_expose_api};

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

    #[test]
    fn reloads_only_a_document_built_without_media_support() {
        assert!(needs_reload_to_expose_api(
            false,
            Some("https://meet.google.com/")
        ));
        // Already loaded with support, or nothing loaded yet: no reload.
        assert!(!needs_reload_to_expose_api(
            true,
            Some("https://meet.google.com/")
        ));
        assert!(!needs_reload_to_expose_api(false, Some("about:blank")));
        assert!(!needs_reload_to_expose_api(false, None));
    }
}
