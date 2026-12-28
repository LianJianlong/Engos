# Engos v0.8.1

Engos 是面向六大行业的独立工程桌面应用。本版从 [v0.7.0](https://github.com/LianJianlong/Engos/tree/v0.7.0) 延续原生 Rust 桌面、顶部菜单、模块工具栏和左侧属性面板。v0.8.0 的框架迁移已撤回，旧版本保留在历史标签中。

[下载 Windows 程序](https://github.com/LianJianlong/Engos/releases/latest) · [使用和验收说明](LOCAL.md) · [第三方软件说明](ATTRIBUTION.md)

v0.8.1 仅发布 Windows x64 安装版和便携版。macOS 用户可下载 [v0.7.0](https://github.com/LianJianlong/Engos/releases/tag/v0.7.0)。

## 工作流

草图 → 3D 建模与 BIM → 工程图 → 属性 → 仿真 → 装配 → 4D → 算量 → 算价 → 审计 → 变更 → 协同。每一步可确认、跳过或返回修改。

- 草图中打开对象捕捉，绘制时靠近直边中点、矩形角点和中心、圆象限点、圆弧中心或弧中点。绿色标记显示落点。辅助点不会改变原有控制点。
- 在 4D 工具栏记录关键帧，打开时间轴并点击日期标记即可暂停并回看。也可按天前后检查施工状态。关键帧是当前会话的日期书签。
- 延用分层轮廓建模和可选的 Open CASCADE 交换。工程复核时请注意简化几何的适用范围。

## 本地构建

使用稳定版 Rust，在仓库根目录运行以下命令。

```sh
cargo test --locked --workspace
cargo run --release --locked -p engcraft-desktop
```
