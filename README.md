# dictpop —— 划词翻译浮窗

Rust + [CPUI](https://github.com/DEEIX-AI/cpui) 写的 Wayland 划词翻译工具，
划选文字自动弹出翻译气泡，多引擎架构对齐 [fluent-read](https://github.com/zy410419993/fluent-read) 的思路。

## 功能

- 监听 Wayland primary selection，划选文字自动弹出无边框气泡（250ms 轮询，≥2 字符触发）
- 自动判断方向：非中文 → 译为中文，中文 → 译为英文
- 引擎：Google 公开 web 端点（免密钥，同 fluent-read google 引擎源）；`translate` 模块预留多引擎扩展位
- 气泡 8 秒自动隐藏，Esc / 关闭按钮随时关；同一文本不重复弹出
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
{ "min_len": 2, "hide_after_sec": 8, "max_len": 2000 }
```

## 依赖

- Wayland + `wl-paste`/`wl-copy`（wl-clipboard）
- 翻译请求走系统代理环境变量（reqwest 默认读取），国内环境建议有代理

## 已知边界

- 气泡位置固定出现在焦点屏幕顶部区域（Wayland 下普通客户端拿不到全局光标坐标）
- 同文本去重：重复划选同一段不会重新弹出（重启应用可重置）
