// dictpop —— 划词翻译浮窗（Rust + CPUI）
// 监听 Wayland primary selection，划选文字自动弹出翻译气泡，思路对齐 fluent-read 的多引擎设计。

pub mod translate {
    use serde_json::Value;
    use std::time::Duration;

    #[derive(Debug, Clone)]
    pub struct Translation {
        pub text: String,
        pub src_lang: String,
        pub engine: &'static str,
    }

    /// 粗略判断是否以中文为主，决定译文目标语言
    pub fn target_for(text: &str) -> &'static str {
        let cjk = text.chars().filter(|c| {
            matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}')
        });
        let cjk = cjk.count();
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        if cjk * 2 > letters && cjk > 0 {
            "en"
        } else {
            "zh-CN"
        }
    }

    /// Google 翻译公开 web 端点（fluent-read google 引擎同源），免密钥
    pub fn google_gtx(text: &str, target: &str) -> Result<Translation, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;
        let url = format!(
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={target}&dt=t&q={}",
            urlencoding::encode(text)
        );
        let resp: Value = client
            .get(&url)
            .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) dictpop/0.1")
            .send()
            .map_err(|e| format!("网络请求失败：{e}"))?
            .json()
            .map_err(|e| format!("响应解析失败：{e}"))?;
        let arr = resp
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v.as_array())
            .ok_or("响应结构异常")?;
        let text: String = arr
            .iter()
            .filter_map(|seg| seg.get(0).and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("");
        if text.is_empty() {
            return Err("翻译结果为空".into());
        }
        let src_lang = resp
            .get(2)
            .and_then(|v| v.as_str())
            .unwrap_or("auto")
            .to_string();
        Ok(Translation { text, src_lang, engine: "google" })
    }

    pub fn translate(text: &str) -> Result<Translation, String> {
        let target = target_for(text);
        google_gtx(text, target)
    }
}

pub mod selection {
    use std::process::Command;

    /// 读取 Wayland primary selection（当前划选的文字）
    pub fn primary() -> Option<String> {
        let out = Command::new("wl-paste")
            .arg("--primary")
            .arg("-n")
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

pub mod config {
    use serde_json::Value;
    use std::path::PathBuf;

    #[derive(Debug, Clone)]
    pub struct Config {
        pub min_len: usize,
        pub hide_after_sec: u64,
        pub max_len: usize,
    }

    impl Default for Config {
        fn default() -> Self {
            Self { min_len: 2, hide_after_sec: 8, max_len: 2000 }
        }
    }

    impl Config {
        pub fn load() -> Self {
            let path: PathBuf = std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(".config/dictpop/config.json"))
                .unwrap_or_default();
            let Ok(raw) = std::fs::read_to_string(path) else {
                return Self::default();
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                return Self::default();
            };
            Self {
                min_len: v.get("min_len").and_then(|x| x.as_u64()).unwrap_or(2) as usize,
                hide_after_sec: v.get("hide_after_sec").and_then(|x| x.as_u64()).unwrap_or(8),
                max_len: v.get("max_len").and_then(|x| x.as_u64()).unwrap_or(2000) as usize,
            }
        }
    }
}

// ---------- 应用 ----------

use cpui::{App, AppControl, Color, Key, Options, Theme, Ui, Window};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum Msg {
    Selection(String),
    Translated(Result<translate::Translation, String>),
    Tick,
}

struct Bubble {
    original: String,
    result: Result<translate::Translation, String>,
}

pub struct DictPopApp {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    started: bool,
    cfg: config::Config,
    bubble: Option<Bubble>,
    shown_at: Option<Instant>,
    last_sel: String,
    theme_set: bool,
}

impl DictPopApp {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            started: false,
            cfg: config::Config::load(),
            bubble: None,
            shown_at: None,
            last_sel: String::new(),
            theme_set: false,
        }
    }

    fn open_bubble(app: &mut AppControl<'_>) {
        if !app.windows().iter().any(|w| *w == Window::named("bubble")) {
            app.open_window(
                Window::named("bubble"),
                Options::new("dictpop")
                    .size(440, 260)
                    .decorations(false)
                    .app_id("dev.zeno.dictpop"),
            );
        }
    }
}

impl App for DictPopApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.theme_set {
            let mut t = Theme::dark();
            t.background = Color::hex(0x1c1b18ee);
            t.surface = Color::hex(0x24231fee);
            ui.set_themes(
                {
                    let mut l = Theme::light();
                    l.background = Color::hex(0xf7f6f1f2);
                    l.surface = Color::hex(0xfdfcfaf2);
                    l.accent = Color::hex(0xb4551e);
                    l.success = Color::hex(0x2e7d43);
                    l
                },
                t,
            );
            self.theme_set = true;
        }

        // 自动隐藏：给 update() 发 Tick 由它关窗
        if let Some(at) = self.shown_at {
            if at.elapsed() > Duration::from_secs(self.cfg.hide_after_sec) {
                let _ = self.tx.send(Msg::Tick);
            }
        }
        ui.request_repaint_after(Duration::from_millis(800));

        if ui.key_pressed(Key::Escape) {
            let _ = self.tx.send(Msg::Tick);
            return;
        }

        let Some(b) = &self.bubble else { return };

        ui.column().p(14).gap(8).fill().children(|ui| {
            ui.row().gap(8).children(|ui| {
                ui.badge(match &b.result {
                    Ok(t) => format!(
                        "{} · {} → {}",
                        t.engine,
                        t.src_lang,
                        translate::target_for(&b.original)
                    ),
                    Err(_) => "翻译失败".to_string(),
                })
                .tone(match &b.result {
                    Ok(_) => cpui::Tone::Accent,
                    Err(_) => cpui::Tone::Danger,
                });
                ui.spacer();
                if let Ok(t) = &b.result {
                    let copy = ui.button("复制").ghost().small().icon(cpui::IconName::Copy);
                    if copy.clicked() {
                        ui.copy_text(&t.text);
                    }
                }
                let close = ui.button("关闭").ghost().small().icon(cpui::IconName::Close);
                if close.clicked() {
                    let _ = self.tx.send(Msg::Tick);
                }
            });

            ui.scroll().fill().children(|ui| {
                ui.text(&b.original).muted().text_sm();
                ui.separator();
                match &b.result {
                    Ok(t) => {
                        ui.text(&t.text).selectable();
                    }
                    Err(e) => {
                        ui.text(e).text_color(cpui::Color::hex(0xd96d5c));
                    }
                }
            });
        });
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        // 启动后台：划选监听线程
        if !self.started {
            self.started = true;
            let tx = self.tx.clone();
            let waker = app.waker();
            let cfg = self.cfg.clone();
            std::thread::spawn(move || {
                let mut last = String::new();
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    let Some(text) = selection::primary() else { continue };
                    let text: String = text.chars().take(cfg.max_len).collect();
                    if text.chars().count() < cfg.min_len || text == last {
                        continue;
                    }
                    last = text.clone();
                    if tx.send(Msg::Selection(text)).is_err() {
                        break;
                    }
                    waker.wake();
                }
            });
        }

        let mut close = false;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Selection(text) => {
                    self.last_sel = text.clone();
                    self.bubble = Some(Bubble { original: text.clone(), result: Err("翻译中…".into()) });
                    self.shown_at = Some(Instant::now());
                    Self::open_bubble(app);
                    let tx = self.tx.clone();
                    let waker = app.waker();
                    std::thread::spawn(move || {
                        let result = translate::translate(&text);
                        let _ = tx.send(Msg::Translated(result));
                        waker.wake();
                    });
                }
                Msg::Translated(result) => {
                    if let Some(b) = &mut self.bubble {
                        b.result = result;
                    }
                    self.shown_at = Some(Instant::now());
                }
                Msg::Tick => close = true,
            }
        }
        if close {
            self.bubble = None;
            self.shown_at = None;
            if app.windows().iter().any(|w| *w == Window::named("bubble")) {
                app.close_window(Window::named("bubble"));
            }
        }
        // 没有窗口也保持运行（后台监听）
        let _ = &self.last_sel;
    }
}

pub fn run_app() -> Result<(), cpui::Error> {
    // 隐藏主窗口：应用本体只是后台监听 + 按需弹泡
    cpui::run(
        Options::new("dictpop")
            .visible(false)
            .size(1, 1)
            .app_id("dev.zeno.dictpop"),
        DictPopApp::new(),
    )
}
