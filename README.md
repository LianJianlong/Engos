<p align="center">
  <img src="apps/desktop-app/assets/engos_icon.png" width="112" height="112" alt="Engos" />
</p>

<h1 align="center">Engos</h1>

<p align="center">
  <strong>全生命周期工程操作系统 · Pure-Rust Zero-Float Parametric CAD / BIM / FEA / 4D / QTO / Costing / Audit Desktop Suite</strong>
</p>

<p align="center">
  <a href="https://github.com/LianJianlong/Engos/releases">下载安装包 (Windows .exe / macOS .dmg)</a> ·
  <a href="https://github.com/LianJianlong/Engos/actions">构建状态 (CI)</a> ·
  <a href="LOCAL.md">本地使用与验收指南</a>
</p>

---

## 简介 (Overview)

**Engos** 是一款面向工程全生命周期的独立原生桌面软件（Pure Rust，无 Web 壳），底层基于开源参数化 3D B-Rep CAD 内核与 GPU 渲染引擎，上层集成 **12 个零浮点（Zero-Float `i128` 纳米 / `Decimal`）工程领域引擎** 与 **12 大核心功能模块**，覆盖从三维参数化建模、工程出图、材料与双标签治理、多物理场仿真、装配与 4D 施工模拟，到精准算量、多体系算价、合规审计、工程变更（VO）与团队协同的完整闭环。

---

## 安装包下载 (Download)

前往 [GitHub Releases](https://github.com/LianJianlong/Engos/releases) 下载最新版本：

- **Windows (x64)**：
  - 安装版：`Engos-*-windows-x64-setup.exe`（含开始菜单、桌面快捷方式与卸载器）
  - 绿色免安装版：`Engos-*-windows-x64-portable.exe`
- **macOS (Apple Silicon M1/M2/M3/M4)**：
  - 磁盘镜像：`Engos-*-macos-arm64.dmg`（拖入 `Applications` 即可；首次打开若触发 Gatekeeper 未签名提示，请在终端执行 `xattr -cr /Applications/Engos.app`）

---

## 六大行业支持 (6 Industry Sectors)

顶栏支持一键切换 6 大工程行业，共用同一工程数据底座与 12 大功能模块：

| 行业 | 典型应用场景 |
| :--- | :--- |
| **综合工程 (Comprehensive)** | 跨专业 EPC 总承包、基础设施与机电一体化项目 |
| **地块规划 (Site Planning)** | 场地平整、挡土墙、土方挖填平衡与管沟规划 |
| **建筑结构 (Building BIM)** | 柱网剪力墙、楼板、幕墙、门窗洞口与配筋算量 |
| **道路工程 (Roadway)** | 路基断面、护栏与线性交通构筑物 |
| **桥梁工程 (Bridge)** | 预应力箱梁、桥墩、支座约束与静力校核 |
| **制造业 (Manufacturing / MEP)** | 机电撬块（Skid）、管道扫掠、压力容器与 DfMA 40ft 运输包络 |

---

## 十二大核心功能模块 (12 Functional Modules)

| 编号 | 模块 | 核心能力 |
| :--- | :--- | :--- |
| **01** | **草图 (Sketch)** | 约束草图、智能尺寸、几何关系与参数驱动轮廓 |
| **02** | **特征 (Features)** | 真 B-Rep 拉伸、切除、旋转、扫描、放样、圆角、倒角、抽壳与特征时间轴 |
| **03** | **工程图 (Drawing)** | 标准三视图、剖面视图、局部放大、智能标注、序号、明细表与 DXF/SVG/PDF 导出 |
| **04** | **属性 (Props & PBS+CBS)** | 原子级 **PBS + CBS 双标签治理**（拒绝半标注）与 **六维材料库**（物理/化学/电磁/价格/6D 碳排/自定义） |
| **05** | **仿真 (Simulation)** | 多物理场求解（静应力、热传导、ISO 12944 腐蚀、EMC 屏蔽）、夹具/载荷配置与求解器 Deck 导出 |
| **06** | **装配 (Assembly)** | 装配配合管理、精确 `i128` 纳米级干涉碰撞检测、爆炸视图与 DfMA 40ft 高柜包络校核 |
| **07** | **4D (Motion & Gantt)** | 制造业设备动作模拟、施工时序编排、甘特图与时间轴播放、5D 现金流 S 曲线与计划 CSV 导出 |
| **08** | **算量 (QTO)** | 零浮点精确工程量自动提取（净体积/面积/质量）、未赋码草稿拦截与算量表导出 |
| **09** | **算价 (Costing)** | 热插拔计价体系（RICS NRM2 / GB 50500 / CSI MasterFormat）、多币种实时换算、自定义费率与 30 年全寿命周期成本（LCC） |
| **10** | **审计 (Audit)** | 工程治理与对账审计（PBS+CBS 覆盖率、QTO–BOQ–税金一致性核验、6D 碳排与碰撞合规审计） |
| **11** | **变更 (VO & Pareto)** | 基准修订对比、VO 工程变更单自动核算（造价/碳排增量）与帕累托性能-造价-碳排多目标优化 |
| **12** | **协同 (SyncOperation)** | 多账号本地签出（编辑锁）、签入发布共享版本、拉取最新与版本备份协同 |

---

## 用户界面与交互设计 (User Interface)

- **顶栏行业与模块切换**：紧凑双下拉菜单选择「行业」与「01–12 模块」，右侧实时显示当前工程含税总造价（BOQ）与 6D 隐含碳排（`tCO2e`）。
- **原生 3D 视口与停靠面板**：
  - 选择 **01 草图 / 02 特征 / 03 工程图** 时，主界面直接呈现原生 GPU 3D 视口、参数化特征树与时间轴；
  - 选择 **04–12 工程模块** 时，右侧自动展开对应的工程功能面板，可随时折叠或调整宽度，不遮挡 3D 模型。
- **内置 AI 助手与 MCP 协议**：沿用内置 AI 助手面板与 MCP Server，并已接入 Engos 12 大模块工具集（`engos_list_modules`、`engos_switch_module`、`engos_bulk_tag_drafts`、`engos_run_simulation`、`engos_audit_summary` 等），支持 AI 直接查询与操作全部 12 个模块。
- **双语与中文字体支持**：内置 `简中 / EN` 一键切换，macOS / Windows 安装包内嵌中文字体（Noto Sans SC / 系统回退），确保界面清晰无乱码。

---

## 本地构建 (Build from Source)

需要安装 Rust 工具链（`rust-toolchain.toml` 自动管理版本 `1.99.1`）：

```bash
# 运行桌面版 Engos
cargo run --release -p solidcraft

# 运行 Engos 12 模块核心测试
cargo test -p engos-modules
```

---

## 开源协议与致谢 (License & Attribution)

- 本项目遵循 **MIT OR Apache-2.0** 开源协议（详见 [LICENSE-MIT](LICENSE-MIT)、[LICENSE-APACHE](LICENSE-APACHE)）。
- 底层 CAD B-Rep 内核、GPU 视口与桌面壳基于开源项目 [SolidCraft](https://github.com/tangency-labs/solidcraft)（MIT / Apache-2.0），详见 [ATTRIBUTION.md](ATTRIBUTION.md) 与 [NOTICE](NOTICE)。
