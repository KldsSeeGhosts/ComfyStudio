use rune::Icon;

pub static SPARK: Icon = Icon {
    name: "comfy-spark",
    view: 16.0,
    body: r#"<path d="M8 1.5L9.8 6.2L14.5 8L9.8 9.8L8 14.5L6.2 9.8L1.5 8L6.2 6.2L8 1.5Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/>"#,
};

pub static GRAPH: Icon = Icon {
    name: "comfy-graph",
    view: 16.0,
    body: r#"<circle cx="4" cy="4.5" r="2" stroke="currentColor" stroke-width="1.25" fill="none"/><circle cx="12" cy="4.5" r="2" stroke="currentColor" stroke-width="1.25" fill="none"/><circle cx="12" cy="11.5" r="2" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M6 4.5H10M5.8 5.4C7.5 6.8 8.2 10.5 10 11.5" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" fill="none"/>"#,
};

pub static GALLERY: Icon = Icon {
    name: "comfy-gallery",
    view: 16.0,
    body: r#"<rect x="2" y="2.5" width="12" height="11" rx="2" stroke="currentColor" stroke-width="1.25" fill="none"/><circle cx="5.5" cy="6" r="1.2" fill="currentColor"/><path d="M2.5 11.5L6 8.2L8.8 10.6L11 8.8L13.5 11.5" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static WORKFLOWS: Icon = Icon {
    name: "comfy-workflows",
    view: 16.0,
    body: r#"<rect x="2" y="2.5" width="5" height="4.5" rx="1" stroke="currentColor" stroke-width="1.25" fill="none"/><rect x="9" y="2.5" width="5" height="4.5" rx="1" stroke="currentColor" stroke-width="1.25" fill="none"/><rect x="5.5" y="9.5" width="5" height="4.5" rx="1" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M4.5 7V8.2H11.5V7M8 8.2V9.5" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static SERVER: Icon = Icon {
    name: "comfy-server",
    view: 16.0,
    body: r#"<rect x="2" y="2.5" width="12" height="4.5" rx="1.2" stroke="currentColor" stroke-width="1.25" fill="none"/><rect x="2" y="9" width="12" height="4.5" rx="1.2" stroke="currentColor" stroke-width="1.25" fill="none"/><circle cx="4.8" cy="4.75" r="0.9" fill="currentColor"/><circle cx="4.8" cy="11.25" r="0.9" fill="currentColor"/>"#,
};

pub static PACKAGE: Icon = Icon {
    name: "comfy-package",
    view: 16.0,
    body: r#"<path d="M8 1.8L13.5 4.8V11.2L8 14.2L2.5 11.2V4.8L8 1.8Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/><path d="M2.5 4.8L8 7.8L13.5 4.8M8 7.8V14.2" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/>"#,
};

#[allow(dead_code)]
pub static PLAY: Icon = Icon {
    name: "comfy-play",
    view: 16.0,
    body: r#"<path d="M4.5 3.2L12.5 8L4.5 12.8V3.2Z" fill="currentColor"/>"#,
};

pub static STOP: Icon = Icon {
    name: "comfy-stop",
    view: 16.0,
    body: r#"<rect x="3.8" y="3.8" width="8.4" height="8.4" rx="1.5" fill="currentColor"/>"#,
};

pub static PLUS: Icon = Icon {
    name: "comfy-plus",
    view: 16.0,
    body: r#"<path d="M8 3.2V12.8M3.2 8H12.8" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

pub static SEARCH: Icon = Icon {
    name: "comfy-search",
    view: 16.0,
    body: r#"<circle cx="7" cy="7" r="4" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M10.2 10.2L13.2 13.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static SETTINGS: Icon = Icon {
    name: "comfy-settings",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.2" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M8 2V3.6M8 12.4V14M2 8H3.6M12.4 8H14M3.8 3.8L4.9 4.9M11.1 11.1L12.2 12.2M12.2 3.8L11.1 4.9M4.9 11.1L3.8 12.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static STAR: Icon = Icon {
    name: "comfy-star",
    view: 16.0,
    body: r#"<path d="M8 2.2L9.7 5.8L13.7 6.3L10.8 9.1L11.5 13.1L8 11.2L4.5 13.1L5.2 9.1L2.3 6.3L6.3 5.8L8 2.2Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/>"#,
};

pub static SAVE: Icon = Icon {
    name: "comfy-save",
    view: 16.0,
    body: r#"<path d="M3 2.5H11.2L13.5 4.8V13.5H3V2.5Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/><path d="M5.5 2.5V6H10.5V2.5M5 13.5V9.2H11V13.5" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/>"#,
};

pub static SUN: Icon = Icon {
    name: "comfy-sun",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.8" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M8 1.8V3.2M8 12.8V14.2M1.8 8H3.2M12.8 8H14.2M3.6 3.6L4.6 4.6M11.4 11.4L12.4 12.4M12.4 3.6L11.4 4.6M4.6 11.4L3.6 12.4" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static MOON: Icon = Icon {
    name: "comfy-moon",
    view: 16.0,
    body: r#"<path d="M12.8 9.8C11.9 11.9 9.7 13.2 7.3 13C4.5 12.8 2.4 10.4 2.5 7.6C2.6 5.2 4.2 3.2 6.4 2.6C5.6 4.1 5.7 6 6.8 7.5C7.9 9 9.8 9.7 11.6 9.4C12 9.3 12.4 9.5 12.8 9.8Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/>"#,
};

pub static TERMINAL: Icon = Icon {
    name: "comfy-terminal",
    view: 16.0,
    body: r#"<rect x="2" y="3" width="12" height="10" rx="1.8" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M4.8 6.2L7 8L4.8 9.8M8.2 10H11.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

#[allow(dead_code)]
pub static REFRESH: Icon = Icon {
    name: "comfy-refresh",
    view: 16.0,
    body: r#"<path d="M13 8A5 5 0 1 1 11.6 4.5M13 2.8V5.6H10.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};
