# dictpop —— 划词翻译浮窗

Rust + [CPUI](https://github.com/DEEIX-AI/cpui) 写的 Wayland 划词翻译工具，
**划选文字后按热键（默认 Mod+X）在光标附近弹出紧凑翻译气泡**，
多引擎架构对齐 [fluent-read](https://github.com/zy410419993/fluent-read) 的思路。

## 功能

- 热键触发（默认）：划选文字 → 按 Mod+X → 气泡在光标附近弹出；也支持划选即翻（config mode="auto"）
- 光标定位：niri window-rule 网格锚点方案——生成 49 条 `default-floating-position` 规则
  （`~/.config/niri/dictpop-rules.kdl`），应用按光标选最近锚点，用窗口标题 `dictpop@r{行}c{列}`
  匹配对应规则，气泡落在光标附近（误差 ≤ 约 115px；Wayland 协议不允许客户端自定位窗口，这是目前最干净的做法）
- 自动判断方向：非中文 → 译为中文，中文 → 译为英文
- 引擎：Google 公开 web 端点（免密钥，同 fluent-read google 引擎源）；`translate` 模块预留多引擎扩展位
- 气泡 8 秒自动隐藏，Esc / 关闭按钮随时关；浮动小窗 320x140，深浅色跟随系统
- badge 显示引擎和语言方向；一键复制译文
- 深浅色主题（暖色调，与 unitd 同一套视觉）

## 运行

```bash
cargo build --release
cp target/release/dictpop ~/.local/bin/
dictpop &          # 后台监听，无主窗口
```

配置（可选）`~/.config/dictpop/config.json`：

```json
{ "mode": "hotkey", "min_len": 1, "hide_after_sec": 8, "max_len": 2000 }
```

## niri 集成

```kdl
// binds.kdl
Mod+X hotkey-overlay-title="划词翻译 Translate selection" { spawn-sh "kill -USR1 $(pgrep -x dictpop) 2>/dev/null || true"; }
```

窗口规则见 `~/.config/niri/dictpop-rules.kdl`（锚点网格由本仓库生成，改屏幕分辨率/布局后可重新生成）

## 依赖

- Wayland + `wl-paste`/`wl-copy`（wl-clipboard）
- 翻译请求走系统代理环境变量（reqwest 默认读取），国内环境建议有代理

## 已知边界

- 光标定位是网格近似（±115px 内），Wayland 客户端无法精确获知/指定窗口位置；若想更准需要 layer-shell UI 框架
- 同文本去重：重复划选同一段不会重新弹出（重启应用可重置）
