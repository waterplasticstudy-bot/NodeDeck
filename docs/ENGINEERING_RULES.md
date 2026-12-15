# NodeDeck 工程规范与防坑铁律（v2.0 Pure-Rust 长期迭代宪章）

> 本文档为仓库唯一工程规则真源。每次开启新会话或启动任何功能迭代、重构、Bug 修复前，AI 与开发者必须先通读并严格遵守以下 5 条铁律与 2 阶段工作流。

---

## 一、 必须强制执行的 5 条工程防坑铁律

### 铁律 1：统一样式与交互标准
- **唯一视觉基准**：所有视图与弹窗必须消费 `crates/nodedeck-ui-kit/src/tokens.rs` 中定义的 `ThemeTokens`（Apple HIG 浅色/深色 + 6 强调色 + 紧凑密度）。
- **公共组件复用**：统一调用 `nodedeck_ui_kit::widgets`（`card`、`sub_panel`、`pill`、`primary_btn`、`secondary_btn`、`danger_btn`、`ring_card`、`area_chart`、`qr_matrix_widget`、`notice_box`、`empty_state`），禁止在视图内私自硬编码不兼容双主题的颜色值。

### 铁律 2：严禁散落硬编码
- **单一常量真源**：所有超时阈值、默认端口/路径、协议元数据表、安全校验正则、13 域防送中、AI 规则集、MRS 镜像与外链统一集中声明在 `crates/nodedeck-domain/src/constants.rs` 并带用途注释。

### 铁律 3：防止重复造轮子（先查后写）
- 编写新能力前必须先查阅 `docs/MODULE_INDEX.md`；同一计算逻辑（节点池归一化、分享链接、单节点 YAML、月费去重、到期计算）在全仓只允许存在 1 份实现。
- 增删改公共模块或 API 后，同次提交原地同步 `docs/MODULE_INDEX.md`。

### 铁律 4：零冗余代码残留
- 全部 4 个 Crate 顶部强制 `#![deny(dead_code, unused_imports)]`。
- 交付前必须全部通过：
  1. `cargo clippy --workspace --all-targets -- -D warnings`
  2. `cargo test --workspace`（含压力基准、远端脚本 LF 检验与全仓隐私防泄漏门禁）

### 铁律 5：文档克制与生命周期管理
- 仓库只维护 4 份活跃核心文档（`README.md` / `README_EN.md`、`CONTRIBUTING.md`、`docs/ENGINEERING_RULES.md`、`docs/MODULE_INDEX.md`），严禁无限新建零散 `.md`，所有变更原地修订覆盖。

---

## 二、 标准开发工作流（不可跳步）
1. **开源调研**：引入新依赖或架构演进前，对比许可证（NodeDeck 为 **MIT**，严禁引入 GPL 强传染代码）、体积与维护状态。
2. **六段方案确认**：重大功能与重构先输出「1. 要做什么 / 2. 界面与交互 / 3. 实现逻辑 / 4. 模块划分 / 5. 特殊情况 / 6. 怎样算合格」经用户确认后实施。

---

## 三、 安全与隐私基线（不可违背）
- 零遥测、零云端中转、零公网端口暴露；演示模式与自动化测试严格使用 RFC 5737 保留 IP（`192.0.2.x` / `198.51.100.x` / `203.0.113.x`）与 `example.com` 占位域。
- 所有远端 SSH 参数、域名、路径与出口代号必须通过白名单正则校验，严禁直接拼接未校验用户输入执行 Shell 命令。
