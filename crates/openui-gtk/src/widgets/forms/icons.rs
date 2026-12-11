//! Lucide icon names (what the Intelligent UI prompt asks models to write) mapped to
//! freedesktop/Adwaita symbolic icons. Unknown names give `None`: the control then shows its
//! text only; no icon is fetched or drawn from model input.

const MAP: &[(&str, &str)] = &[
    ("plus", "list-add-symbolic"),
    ("minus", "list-remove-symbolic"),
    ("x", "window-close-symbolic"),
    ("check", "object-select-symbolic"),
    ("trash", "user-trash-symbolic"),
    ("trash-2", "user-trash-symbolic"),
    ("search", "system-search-symbolic"),
    ("send", "document-send-symbolic"),
    ("play", "media-playback-start-symbolic"),
    ("pause", "media-playback-pause-symbolic"),
    ("skip-forward", "media-skip-forward-symbolic"),
    ("rotate-ccw", "edit-undo-symbolic"),
    ("undo", "edit-undo-symbolic"),
    ("refresh-cw", "view-refresh-symbolic"),
    ("refresh-ccw", "view-refresh-symbolic"),
    ("settings", "emblem-system-symbolic"),
    ("info", "dialog-information-symbolic"),
    ("copy", "edit-copy-symbolic"),
    ("clipboard", "edit-paste-symbolic"),
    ("pencil", "document-edit-symbolic"),
    ("edit", "document-edit-symbolic"),
    ("save", "document-save-symbolic"),
    ("download", "folder-download-symbolic"),
    ("share", "emblem-shared-symbolic"),
    ("share-2", "emblem-shared-symbolic"),
    ("external-link", "send-to-symbolic"),
    ("heart", "emblem-favorite-symbolic"),
    ("star", "starred-symbolic"),
    ("calendar", "x-office-calendar-symbolic"),
    ("clock", "preferences-system-time-symbolic"),
    ("timer", "alarm-symbolic"),
    ("alarm-clock", "alarm-symbolic"),
    ("mail", "mail-unread-symbolic"),
    ("user", "avatar-default-symbolic"),
    ("home", "go-home-symbolic"),
    ("arrow-left", "go-previous-symbolic"),
    ("arrow-right", "go-next-symbolic"),
    ("arrow-up", "go-up-symbolic"),
    ("arrow-down", "go-down-symbolic"),
    ("chevron-left", "go-previous-symbolic"),
    ("chevron-right", "go-next-symbolic"),
    ("chevron-up", "go-up-symbolic"),
    ("chevron-down", "go-down-symbolic"),
    ("menu", "open-menu-symbolic"),
    ("more-horizontal", "view-more-horizontal-symbolic"),
    ("ellipsis", "view-more-horizontal-symbolic"),
    ("more-vertical", "view-more-symbolic"),
    ("map-pin", "mark-location-symbolic"),
    ("phone", "call-start-symbolic"),
    ("camera", "camera-photo-symbolic"),
    ("image", "image-x-generic-symbolic"),
    ("file", "text-x-generic-symbolic"),
    ("file-text", "text-x-generic-symbolic"),
    ("folder", "folder-symbolic"),
    ("lock", "changes-prevent-symbolic"),
    ("unlock", "changes-allow-symbolic"),
    ("eye", "view-reveal-symbolic"),
    ("bell", "preferences-system-notifications-symbolic"),
    ("help-circle", "help-about-symbolic"),
    ("circle-help", "help-about-symbolic"),
    ("alert-triangle", "dialog-warning-symbolic"),
    ("triangle-alert", "dialog-warning-symbolic"),
    ("alert-circle", "dialog-error-symbolic"),
    ("circle-alert", "dialog-error-symbolic"),
    ("zoom-in", "zoom-in-symbolic"),
    ("zoom-out", "zoom-out-symbolic"),
    ("volume-2", "audio-volume-high-symbolic"),
    ("sun", "weather-clear-symbolic"),
    ("moon", "weather-clear-night-symbolic"),
    ("list", "view-list-symbolic"),
    ("grid", "view-grid-symbolic"),
    ("layout-grid", "view-grid-symbolic"),
    ("link", "insert-link-symbolic"),
    ("log-out", "system-log-out-symbolic"),
    ("power", "system-shutdown-symbolic"),
    ("bookmark", "bookmark-new-symbolic"),
    ("sort-asc", "view-sort-ascending-symbolic"),
    ("history", "document-open-recent-symbolic"),
];

/// The symbolic icon for a lucide name, if this SDK knows one.
pub(super) fn symbolic(lucide: &str) -> Option<&'static str> {
    MAP.iter().find(|(l, _)| *l == lucide).map(|(_, g)| *g)
}

#[cfg(test)]
mod tests {
    #[test]
    fn maps_common_names_and_refuses_unknown() {
        assert_eq!(super::symbolic("plus"), Some("list-add-symbolic"));
        assert_eq!(super::symbolic("../../etc/passwd"), None);
    }
}
