//! Lucide icon names (what the model writes) → freedesktop symbolic icon names (what a GTK
//! icon theme has). No icon files are bundled: a name without a mapping, or one the current
//! icon theme lacks, falls back to a neutral glyph so a layout never breaks.

/// Lucide name → symbolic icon. Only names with a close native equivalent are listed.
pub(crate) const LUCIDE: &[(&str, &str)] = &[
    ("info", "dialog-information-symbolic"),
    ("circle-help", "help-about-symbolic"),
    ("help-circle", "help-about-symbolic"),
    ("alert-triangle", "dialog-warning-symbolic"),
    ("triangle-alert", "dialog-warning-symbolic"),
    ("alert-circle", "dialog-error-symbolic"),
    ("circle-alert", "dialog-error-symbolic"),
    ("check", "object-select-symbolic"),
    ("check-circle", "emblem-ok-symbolic"),
    ("circle-check", "emblem-ok-symbolic"),
    ("x", "window-close-symbolic"),
    ("plus", "list-add-symbolic"),
    ("minus", "list-remove-symbolic"),
    ("search", "system-search-symbolic"),
    ("settings", "emblem-system-symbolic"),
    ("home", "go-home-symbolic"),
    ("house", "go-home-symbolic"),
    ("star", "starred-symbolic"),
    ("heart", "emblem-favorite-symbolic"),
    ("clock", "alarm-symbolic"),
    ("timer", "alarm-symbolic"),
    ("alarm-clock", "alarm-symbolic"),
    ("calendar", "x-office-calendar-symbolic"),
    ("calendar-days", "x-office-calendar-symbolic"),
    ("map-pin", "mark-location-symbolic"),
    ("map", "find-location-symbolic"),
    ("navigation", "find-location-symbolic"),
    ("mail", "mail-unread-symbolic"),
    ("send", "mail-send-symbolic"),
    ("phone", "call-start-symbolic"),
    ("user", "avatar-default-symbolic"),
    ("users", "system-users-symbolic"),
    ("lock", "changes-prevent-symbolic"),
    ("unlock", "changes-allow-symbolic"),
    ("shield", "security-high-symbolic"),
    ("shield-check", "security-high-symbolic"),
    ("file", "text-x-generic-symbolic"),
    ("file-text", "x-office-document-symbolic"),
    ("folder", "folder-symbolic"),
    ("image", "image-x-generic-symbolic"),
    ("camera", "camera-photo-symbolic"),
    ("video", "camera-video-symbolic"),
    ("music", "audio-x-generic-symbolic"),
    ("volume-2", "audio-volume-high-symbolic"),
    ("mic", "audio-input-microphone-symbolic"),
    ("play", "media-playback-start-symbolic"),
    ("pause", "media-playback-pause-symbolic"),
    ("square", "media-playback-stop-symbolic"),
    ("skip-forward", "media-skip-forward-symbolic"),
    ("skip-back", "media-skip-backward-symbolic"),
    ("refresh-cw", "view-refresh-symbolic"),
    ("rotate-cw", "object-rotate-right-symbolic"),
    ("rotate-ccw", "object-rotate-left-symbolic"),
    ("trash", "user-trash-symbolic"),
    ("trash-2", "user-trash-symbolic"),
    ("edit", "document-edit-symbolic"),
    ("pencil", "document-edit-symbolic"),
    ("copy", "edit-copy-symbolic"),
    ("clipboard", "edit-paste-symbolic"),
    ("download", "folder-download-symbolic"),
    ("upload", "send-to-symbolic"),
    ("share", "emblem-shared-symbolic"),
    ("link", "insert-link-symbolic"),
    ("external-link", "send-to-symbolic"),
    ("bookmark", "user-bookmarks-symbolic"),
    ("tag", "bookmark-new-symbolic"),
    ("bell", "preferences-system-notifications-symbolic"),
    ("message-circle", "chat-message-new-symbolic"),
    ("message-square", "chat-message-new-symbolic"),
    ("globe", "web-browser-symbolic"),
    ("wifi", "network-wireless-symbolic"),
    ("bluetooth", "bluetooth-symbolic"),
    ("battery", "battery-good-symbolic"),
    ("zap", "thunderbolt-symbolic"),
    ("sun", "weather-clear-symbolic"),
    ("moon", "weather-clear-night-symbolic"),
    ("cloud", "weather-overcast-symbolic"),
    ("cloud-rain", "weather-showers-symbolic"),
    ("cloud-snow", "weather-snow-symbolic"),
    ("wind", "weather-windy-symbolic"),
    ("snowflake", "weather-snow-symbolic"),
    ("thermometer", "weather-severe-alert-symbolic"),
    ("sunrise", "daytime-sunrise-symbolic"),
    ("sunset", "daytime-sunset-symbolic"),
    ("printer", "printer-symbolic"),
    ("monitor", "video-display-symbolic"),
    ("laptop", "computer-symbolic"),
    ("smartphone", "phone-symbolic"),
    ("tablet", "tablet-symbolic"),
    ("keyboard", "input-keyboard-symbolic"),
    ("mouse", "input-mouse-symbolic"),
    ("gamepad-2", "input-gaming-symbolic"),
    ("hard-drive", "drive-harddisk-symbolic"),
    ("server", "network-server-symbolic"),
    ("database", "drive-multidisk-symbolic"),
    ("cpu", "applications-system-symbolic"),
    ("terminal", "utilities-terminal-symbolic"),
    ("code", "applications-engineering-symbolic"),
    ("wrench", "applications-engineering-symbolic"),
    ("flask-conical", "applications-science-symbolic"),
    ("calculator", "accessories-calculator-symbolic"),
    ("book", "accessories-dictionary-symbolic"),
    ("book-open", "accessories-dictionary-symbolic"),
    ("graduation-cap", "applications-science-symbolic"),
    ("shopping-cart", "emblem-documents-symbolic"),
    ("package", "package-x-generic-symbolic"),
    ("gift", "package-x-generic-symbolic"),
    ("eye", "view-reveal-symbolic"),
    ("eye-off", "view-conceal-symbolic"),
    ("filter", "view-sort-descending-symbolic"),
    ("list", "view-list-symbolic"),
    ("list-ordered", "view-list-ordered-symbolic"),
    ("grid", "view-grid-symbolic"),
    ("layout-grid", "view-app-grid-symbolic"),
    ("menu", "open-menu-symbolic"),
    ("more-horizontal", "view-more-horizontal-symbolic"),
    ("ellipsis", "view-more-horizontal-symbolic"),
    ("more-vertical", "view-more-symbolic"),
    ("chevron-down", "pan-down-symbolic"),
    ("chevron-up", "pan-up-symbolic"),
    ("chevron-left", "pan-start-symbolic"),
    ("chevron-right", "pan-end-symbolic"),
    ("arrow-left", "go-previous-symbolic"),
    ("arrow-right", "go-next-symbolic"),
    ("arrow-up", "go-up-symbolic"),
    ("arrow-down", "go-down-symbolic"),
    ("trending-up", "go-up-symbolic"),
    ("trending-down", "go-down-symbolic"),
    ("log-out", "system-log-out-symbolic"),
    ("power", "system-shutdown-symbolic"),
    ("smile", "face-smile-symbolic"),
    ("frown", "face-sad-symbolic"),
    ("flag", "emoji-flags-symbolic"),
    ("utensils", "emoji-food-symbolic"),
    ("coffee", "emoji-food-symbolic"),
    ("leaf", "emoji-nature-symbolic"),
    ("tree-pine", "emoji-nature-symbolic"),
    ("plane", "emoji-travel-symbolic"),
    ("car", "emoji-travel-symbolic"),
    ("bike", "emoji-travel-symbolic"),
    ("trophy", "emoji-activities-symbolic"),
    ("dumbbell", "emoji-activities-symbolic"),
    ("activity", "emoji-activities-symbolic"),
    ("sparkles", "starred-symbolic"),
    ("palette", "preferences-color-symbolic"),
    ("type", "font-x-generic-symbolic"),
    ("bold", "format-text-bold-symbolic"),
    ("italic", "format-text-italic-symbolic"),
    ("languages", "preferences-desktop-locale-symbolic"),
    ("accessibility", "preferences-desktop-accessibility-symbolic"),
];

/// The symbolic icon for a model-written lucide name. Upstream accepts `MapPin`, `map_pin`
/// and `map pin` for `map-pin`; so does this.
pub(crate) fn symbolic_for(name: &str) -> Option<&'static str> {
    let mut norm = String::with_capacity(name.len() + 4);
    for (i, c) in name.trim().chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && !norm.ends_with('-') {
                norm.push('-');
            }
            norm.push(c.to_ascii_lowercase());
        } else if c == '_' || c == ' ' {
            norm.push('-');
        } else {
            norm.push(c);
        }
    }
    LUCIDE.iter().find(|(l, _)| *l == norm).map(|(_, s)| *s)
}

/// Neutral glyph for unknown icon names.
pub(crate) const FALLBACK: &str = "media-record-symbolic";

/// The icon name to show, checking the display's icon theme when one is available.
pub(crate) fn resolve(name: &str) -> &'static str {
    let Some(icon) = symbolic_for(name) else { return FALLBACK };
    if let Some(display) = gtk::gdk::Display::default()
        && !gtk::IconTheme::for_display(&display).has_icon(icon)
    {
        return FALLBACK;
    }
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalized_like_upstream() {
        assert_eq!(symbolic_for("map-pin"), Some("mark-location-symbolic"));
        assert_eq!(symbolic_for("MapPin"), Some("mark-location-symbolic"));
        assert_eq!(symbolic_for("map_pin"), Some("mark-location-symbolic"));
        assert_eq!(symbolic_for("map pin"), Some("mark-location-symbolic"));
        assert_eq!(symbolic_for("no-such-icon"), None);
    }
}
