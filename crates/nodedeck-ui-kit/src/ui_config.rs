//! UI 参数唯一入口。尺寸使用 egui 逻辑像素，时间和业务单位见各常量。

/// 交互时序与轮询策略。
pub mod timing {
    /// 普通提示停留毫秒数，影响全部非错误消息。
    pub const TOAST_DURATION_MS: u64 = 3500;
    /// 错误提示停留毫秒数，影响全部红色消息。
    pub const TOAST_ERROR_DURATION_MS: u64 = 5500;
    /// 浮层最大条数，超出时淘汰最早消息。
    pub const TOAST_MAX_STACK: usize = 3;
    /// 空闲唤醒间隔毫秒数，影响托盘响应和待机功耗。
    pub const REPAINT_IDLE_MS: u64 = 1200;
    /// 活跃重绘间隔毫秒数，影响任务反馈和提示倒计时。
    pub const REPAINT_ACTIVE_MS: u64 = 120;
    /// 远端面板重绘间隔毫秒数，影响面板可见时的刷新。
    pub const REPAINT_REMOTE_PANEL_MS: u64 = 800;
    /// 远端查询周期秒数，影响面板数据请求频率。
    pub const REMOTE_PANEL_POLL_SEC: u64 = 2;
    /// 自动轮询最小秒数，限制设置和实际调度的最高频率。
    pub const POLL_INTERVAL_MIN_SEC: u64 = 5;
    /// 自动轮询最大秒数，限制设置和实际调度的最长周期。
    pub const POLL_INTERVAL_MAX_SEC: u64 = 60;
    /// 关闭等待毫秒数，限制托盘及窗口退出时的内核清理。
    pub const SHUTDOWN_TIMEOUT_MS: u64 = 600;
    /// 页头轮询选项（秒），0 表示手动刷新，顺序即显示顺序。
    pub const POLL_INTERVAL_OPTIONS_SEC: [u64; 4] = [5, 10, 30, 0];
}

/// 原生窗口尺寸。
pub mod window {
    /// 初始窗口宽度，影响首次启动。
    pub const DEFAULT_WIDTH: f32 = 1280.0;
    /// 初始窗口高度，影响首次启动。
    pub const DEFAULT_HEIGHT: f32 = 820.0;
    /// 可缩放最小宽度，决定半屏布局下限。
    pub const MIN_WIDTH: f32 = 860.0;
    /// 可缩放最小高度，决定可见滚动区下限。
    pub const MIN_HEIGHT: f32 = 600.0;
}

/// 响应式布局与间距。
pub mod layout {
    /// 窄窗断点，控制主壳侧栏和内容区密度。
    pub const BREAKPOINT_COMPACT_SIDEBAR: f32 = 1040.0;
    /// 常规侧栏宽度，影响宽屏主画布余量。
    pub const SIDEBAR_WIDTH_NORMAL: f32 = 232.0;
    /// 紧凑侧栏宽度，影响半屏主画布余量。
    pub const SIDEBAR_WIDTH_COMPACT: f32 = 184.0;
    /// 常规页边距，作用于主画布四周。
    pub const PAGE_MARGIN_NORMAL: i8 = 22;
    /// 紧凑页边距，作用于小窗及紧凑模式。
    pub const PAGE_MARGIN_COMPACT: i8 = 14;
    /// 常规卡片内距，影响卡片及弹窗内容空间。
    pub const CARD_PAD_NORMAL: i8 = 16;
    /// 紧凑卡片内距，影响卡片及弹窗内容空间。
    pub const CARD_PAD_COMPACT: i8 = 12;
    /// 子面板内距，影响嵌套卡片内容空间。
    pub const SUB_PANEL_PAD: i8 = 12;
    /// 常规间隔，影响网格和组件间距。
    pub const GAP_NORMAL: f32 = 14.0;
    /// 紧凑间隔，影响窄窗和紧凑模式排列。
    pub const GAP_COMPACT: f32 = 10.0;
    /// 仪表最小列宽，决定总览圆环换行。
    pub const GRID_MIN_RING_CARD_W: f32 = 230.0;
    /// 图表最小列宽，决定双图并排条件。
    pub const GRID_MIN_CHART_CARD_W: f32 = 430.0;
    /// 信息卡最小列宽，影响总览详情折行。
    pub const GRID_MIN_INFO_CARD_W: f32 = 420.0;
    /// 服务商卡最小列宽，影响资产网格。
    pub const GRID_MIN_PROVIDER_CARD_W: f32 = 300.0;
    /// 出口卡最小列宽，影响多出口布局。
    pub const GRID_MIN_EXIT_TILE_W: f32 = 320.0;
    /// 代理节点最小列宽，影响策略组换行。
    pub const GRID_MIN_MIHOMO_NODE_W: f32 = 210.0;
    /// 导出器分栏宽度下限，决定单双栏切换。
    pub const EXPORTER_SPLIT_MIN_W: f32 = 960.0;
    /// 导出器左栏比例，影响预览剩余宽度。
    pub const EXPORTER_LEFT_RATIO: f32 = 0.45;
    /// 侧栏外框内距，控制导航可用宽度。
    pub const SIDEBAR_PAD: i8 = 12;
    /// 可用高度不足时压缩侧栏纵向间距，保证小窗底部操作可达。
    pub const SIDEBAR_SHORT_HEIGHT: f32 = 700.0;
    /// 短窗口导航项间距，影响十个页面入口的总高度。
    pub const NAV_GAP_SHORT: f32 = 1.0;
    /// 极小间距，控制同组控件的纵向距离。
    pub const SPACE_XS: f32 = 4.0;
    /// 小间距，控制图标与文字及分组留白。
    pub const SPACE_SM: f32 = 8.0;
    /// 标准描边线宽，影响按钮、面板和卡片。
    pub const BORDER: f32 = 1.0;
    /// 小圆角半径，影响控件及嵌套面板。
    pub const RADIUS_SM: u8 = 10;
    /// 中圆角半径，影响主卡片和。
    pub const RADIUS_MD: u8 = 14;
    /// 大圆角半径，影响模态窗口。
    pub const RADIUS_LG: u8 = 18;
    /// 水平间距相对网格的比例，控制行内密度。
    pub const SPACING_X_RATIO: f32 = 0.75;
    /// 垂直间距相对网格的比例，控制段落密度。
    pub const SPACING_Y_RATIO: f32 = 0.65;
    /// 同行高度缓存的宽度分桶，单位 px；修改影响缓存键粒度。
    pub const WIDTH_BUCKET: f32 = 16.0;
    /// 两端行布局给予左侧的宽度比例；修改影响宽屏标题与工具条的可用空间。
    pub const SPLIT_ROW_LEFT_RATIO: f32 = 0.5;
}

/// 全局文字层级。
pub mod typography {
    /// 页头标题字号，影响全部导航页面。
    pub const PAGE_TITLE: f32 = 26.0;
    /// 核心读数字号，影响仪表大数字。
    pub const HERO_NUM: f32 = 25.0;
    /// 区块标题字号，影响分区与品牌文字。
    pub const SECTION_TITLE: f32 = 15.0;
    /// 卡片标题字号，影响公共卡片层级。
    pub const CARD_TITLE: f32 = 14.0;
    /// 正文字号，影响默认标签和按钮。
    pub const BODY: f32 = 13.0;
    /// 小字号，影响次级信息与图例。
    pub const SMALL: f32 = 12.0;
    /// 辅助字号，影响徽标和坐标轴。
    pub const CAPTION: f32 = 11.0;
    /// 等宽字号，影响代码与链接预览。
    pub const MONO: f32 = 12.0;
}

/// 组件尺寸与交互阈值。
pub mod components {
    /// 日志行数选项，影响日志查询工具栏和默认请求量。
    pub const LOG_LINES: [u64; 3] = [60, 120, 300];
    /// 远端连接列表占窗口高度的比例，为规则区与工具条保留空间。
    pub const REMOTE_TABLE_RATIO: f32 = 0.48;
    /// 预览与日志滚动区最小高度，保证窄窗可读。
    pub const TEXT_PANEL_MIN_H: f32 = 200.0;
    /// 成品预览占窗口高度的比例，随窗口缩放。
    pub const EXPORT_PREVIEW_RATIO: f32 = 0.46;
    /// 成品名称输入宽度，影响导出操作栏折行。
    pub const EXPORT_FILENAME_W: f32 = 180.0;
    /// 可用 TCP/UDP 服务端口，影响设置、入站和向导的端口输入边界。
    pub const PORT_RANGE: std::ops::RangeInclusive<u16> = 1..=u16::MAX;
    /// 机器编辑器允许 0 表示自动选择端口，其他数值遵循标准端口范围。
    pub const OPTIONAL_PORT_RANGE: std::ops::RangeInclusive<u16> = 0..=u16::MAX;
    /// 终端起始列数，影响首帧画布和 PTY 初次握手。
    pub const TERM_INITIAL_COLS: u16 = 110;
    /// 终端起始行数，影响首次连接可显示的行数。
    pub const TERM_INITIAL_ROWS: u16 = 32;
    /// 快捷命令名称宽度，影响终端抽屉布局。
    pub const TERM_SNIPPET_NAME_W: f32 = 120.0;
    /// 快捷命令内容宽度，影响终端抽屉换行。
    pub const TERM_SNIPPET_CMD_W: f32 = 240.0;
    /// 节点选择器的期望宽度，限制超长节点名对操作区的影响。
    pub const NODE_PICKER_W: f32 = 210.0;
    /// 月流量输入范围（GB），限制设置页拖动和键入。
    pub const QUOTA_GB_RANGE: std::ops::RangeInclusive<u64> = 10..=100_000;
    /// 表单标签列宽度，剩余空间由输入框填满。
    pub const FORM_LABEL_W: f32 = 170.0;
    /// 配置向导证书输入框的初始可见行数。
    pub const WIZARD_PEM_ROWS: usize = 3;
    /// 向导生成的分享链接预览可见行数。
    pub const WIZARD_LINK_ROWS: usize = 4;
    /// 本机 Mihomo 测速超时下限，单位毫秒，影响 DIY 输入约束。
    pub const MIHOMO_DELAY_MIN_MS: u64 = nodedeck_domain::constants::MIHOMO_DELAY_MIN_MS;
    /// 本机 Mihomo 测速超时上限，单位毫秒，影响 DIY 输入约束。
    pub const MIHOMO_DELAY_MAX_MS: u64 = nodedeck_domain::constants::MIHOMO_DELAY_MAX_MS;
    /// 按钮按压时的色彩混合量，影响全部强调色交互。
    pub const ACTIVE_TINT: f32 = 0.18;
    /// 悬停色彩混合量，影响全部按钮的悬停反馈。
    pub const HOVER_TINT: f32 = 0.1;
    /// 语义描边不透明度，影响提示与危险操作边线。
    pub const TONE_BORDER_OPACITY: f32 = 0.45;
    /// 宽屏图表单卡宽度断点，超过此值增加图表高度。
    pub const WIDE_CHART_WIDTH: f32 = 640.0;
    /// 品牌图标边长，影响侧栏品牌区。
    pub const APP_ICON_SIZE: f32 = 36.0;
    /// 标准按钮最小高度，控制工具条点击区域。
    pub const BTN_HEIGHT: f32 = 32.0;
    /// 小按钮高度，控制分段选项及紧凑导航。
    pub const BTN_HEIGHT_SM: f32 = 26.0;
    /// 按钮水平内距，影响所有操作按钮宽度。
    pub const BTN_PAD_X: f32 = 13.0;
    /// 按钮垂直内距，影响所有操作按钮高度。
    pub const BTN_PAD_Y: f32 = 6.0;
    /// 胶囊水平内距，影响状态行换行。
    pub const PILL_PAD_X: i8 = 10;
    /// 胶囊垂直内距，影响状态行高度。
    pub const PILL_PAD_Y: i8 = 4;
    /// 圆环边长，影响仪表卡右侧留白。
    pub const RING_SIZE: f32 = 66.0;
    /// 圆环线宽，影响轨道与进度弧。
    pub const RING_STROKE: f32 = 6.5;
    /// 常规图高，影响普通窗口绘图区。
    pub const CHART_HEIGHT_NORMAL: f32 = 168.0;
    /// 宽屏图高，影响大屏绘图区。
    pub const CHART_HEIGHT_WIDE: f32 = 200.0;
    /// 进度条高度，影响通用进度与倒计时。
    pub const PROGRESS_HEIGHT: f32 = 6.0;
    /// 小弹窗首选宽度，影响操作确认框。
    pub const MODAL_WIDTH_SM: f32 = 460.0;
    /// 中弹窗首选宽度，影响二维码预览。
    pub const MODAL_WIDTH_MD: f32 = 580.0;
    /// 大弹窗首选宽度，影响复杂表单。
    pub const MODAL_WIDTH_LG: f32 = 760.0;
    /// 弹窗宽度占视口上限，保证左右留白。
    pub const MODAL_MAX_WIDTH_RATIO: f32 = 0.92;
    /// 弹窗高度占视口上限，超过后内部滚动。
    pub const MODAL_MAX_HEIGHT_RATIO: f32 = 0.84;
    /// 浮层首选宽度，影响提示文本折行。
    pub const TOAST_WIDTH: f32 = 360.0;
    /// 浮层右边距，影响全部提示位置。
    pub const TOAST_OFFSET_X: f32 = 20.0;
    /// 浮层下边距，影响全部提示位置。
    pub const TOAST_OFFSET_Y: f32 = 20.0;
    /// 二维码边长，影响分享预览。
    pub const QR_SIZE_PX: f32 = 196.0;
    /// 表格行高，影响连接及规则列表密度。
    pub const TABLE_ROW_HEIGHT: f32 = 30.0;
    /// 测速默认超时毫秒数，影响节点与策略组测试。
    pub const MIHOMO_DELAY_TIMEOUT_MS: u64 = nodedeck_domain::constants::DEFAULT_MIHOMO_DELAY_MS;
    /// 良好延迟上限毫秒数，影响延迟徽标绿色区间。
    pub const RTT_GOOD_MS: u64 = 180;
    /// 警示延迟上限毫秒数，超过后延迟徽标显示红色。
    pub const RTT_WARN_MS: u64 = 350;
    /// 终端画布最小高度，影响小窗可用行数。
    pub const TERM_MIN_HEIGHT: f32 = 260.0;
    /// 终端脚本面板高度，影响终端画布分配。
    pub const TERM_SNIPPETS_PANEL_H: f32 = 155.0;
    /// 终端最小字号，限制缩小操作。
    pub const TERM_FONT_MIN: f32 = 11.0;
    /// 终端最大字号，限制放大操作。
    pub const TERM_FONT_MAX: f32 = 20.0;
    /// 终端默认字号，影响首次打开和重置。
    pub const TERM_DEFAULT_FONT: f32 = nodedeck_domain::constants::DEFAULT_TERM_FONT;
    /// 分段控件内边距，决定选中块的外圈空间。
    pub const SEGMENT_INSET: i8 = 3;
    /// 分段控件单项最小宽度，影响轮询选项点击范围。
    pub const SEGMENT_MIN_W: f32 = 46.0;
    /// 小徽标水平内距，影响侧栏右侧读数。
    pub const BADGE_PAD_X: i8 = 6;
    /// 小徽标垂直内距，影响导航项高度。
    pub const BADGE_PAD_Y: i8 = 2;
    /// 语义色条宽度，作用于所有浮层消息。
    pub const TOAST_STRIPE: f32 = 4.0;
    /// 二维码静区模块数，影响扫码留白。
    pub const QR_QUIET_MODULES: usize = 4;
    /// 节点链接预览行数，影响分享弹窗高度。
    pub const QR_LINK_ROWS: usize = 3;
    /// 配置预览行数，影响分享弹窗高度。
    pub const QR_YAML_ROWS: usize = 4;
}

/// 图表几何与采样展示配置，统一影响圆环及面积图。
pub mod chart {
    /// 圆环信息与正文间距，影响所有指标卡。
    pub const RING_BODY_GAP: f32 = 10.0;
    /// 圆环正文最小高度，影响各指标卡的自然高度。
    pub const RING_BODY_MIN_H: f32 = 70.0;
    /// 圆环最大细分段数，影响曲线平滑度。
    pub const RING_SEGMENTS: usize = 96;
    /// 百分数上限，影响圆环进度归一化。
    pub const PERCENT_MAX: f32 = 100.0;
    /// 图表标题与绘图区间距，影响所有面积图。
    pub const HEADER_GAP: f32 = 10.0;
    /// 图表最低高度，防止外部传入过小绘图区。
    pub const MIN_HEIGHT: f32 = 100.0;
    /// 左坐标轴留白，影响 Y 轴标签容纳宽度。
    pub const AXIS_LEFT: f32 = 42.0;
    /// 顶部留白，影响曲线顶端空间。
    pub const AXIS_TOP: f32 = 8.0;
    /// 右侧留白，影响终点圆点裁剪边界。
    pub const AXIS_RIGHT: f32 = 6.0;
    /// 底部留白，影响时间刻度容纳高度。
    pub const AXIS_BOTTOM: f32 = 24.0;
    /// 坐标标签离轴距离，影响两轴标签间隔。
    pub const AXIS_LABEL_GAP: f32 = 6.0;
    /// Y 轴网格区间数，影响水平参考线数量。
    pub const Y_INTERVALS: usize = 3;
    /// 时间轴刻度数，影响底部时间标签密度。
    pub const TIME_TICKS: usize = 3;
    /// 最小 Y 轴范围，影响空值与全零曲线。
    pub const MIN_Y_MAX: f32 = 1.0;
    /// Y 轴余量倍率，影响峰值上方空间。
    pub const Y_HEADROOM: f32 = 1.15;
    /// 网格线宽度，影响图表参考线。
    pub const GRID_STROKE: f32 = 1.0;
    /// 曲线宽度，影响所有面积图线条。
    pub const LINE_STROKE: f32 = 1.8;
    /// 深色面积顶端透明度，影响渐变填充。
    pub const FILL_ALPHA_DARK: u8 = 60;
    /// 浅色面积顶端透明度，影响渐变填充。
    pub const FILL_ALPHA_LIGHT: u8 = 44;
    /// 最新采样圆点半径，影响曲线终点。
    pub const END_DOT_RADIUS: f32 = 2.5;
    /// 终点圆点描边宽度，影响曲线端点的识别度。
    pub const DOT_BORDER: f32 = 1.5;
    /// 悬浮圆点半径，影响选中采样的提示。
    pub const HOVER_DOT_RADIUS: f32 = 3.5;
    /// 悬浮十字准星宽度，影响采样定位线。
    pub const CROSSHAIR_STROKE: f32 = 1.0;
}

pub mod demo {
    /// 演示入站吞吐量样本，影响总览演示曲线，单位 Mbps。
    pub const RX_HISTORY: [f32; 8] = [18.4, 24.1, 29.5, 22.8, 34.2, 31.6, 38.9, 34.2];
    /// 演示出站吞吐量样本，影响总览演示曲线，单位 Mbps。
    pub const TX_HISTORY: [f32; 8] = [16.1, 21.0, 26.8, 20.4, 32.0, 29.8, 36.1, 32.9];
    /// 演示 CPU 百分比样本，影响总览演示曲线。
    pub const CPU_HISTORY: [f32; 8] = [11.0, 13.5, 16.2, 14.8, 12.1, 15.6, 14.2, 14.2];
    /// 演示内存百分比样本，影响总览演示曲线。
    pub const MEM_HISTORY: [f32; 8] = [18.5, 19.1, 20.3, 20.0, 20.5, 20.4, 20.4, 20.4];
    /// 演示曲线每个采样点的间隔秒数，影响时间轴跨度。
    pub const SAMPLE_INTERVAL_SEC: u64 = 10;
}

/// 浮层几何、透明度按浅色和深色排列，颜色统一由主题生成。
pub mod elevation {
    /// 遮罩透明度，影响所有模态窗口后方的明暗。
    pub const BACKDROP_ALPHA: [u8; 2] = [92, 143];
    /// 卡片投影（纵向偏移、模糊半径、透明度），影响所有信息卡。
    pub const CARD: [(i8, u8, u8); 2] = [(2, 12, 12), (4, 18, 115)];
    /// 弹窗投影（纵向偏移、模糊半径、透明度），影响所有模态框。
    pub const MODAL: (i8, u8, u8) = (24, 60, 61);
    /// 消息投影（纵向偏移、模糊半径、透明度），影响所有 Toast。
    pub const TOAST: (i8, u8, u8) = (12, 30, 56);
}

/// 总览、成员账本、审计与远端连接表共用参数。
pub mod monitor {
    /// GiB 与字节换算系数，影响总览月流量用量显示。
    pub const BYTES_PER_GIB: f64 = 1_073_741_824.0;
    /// 成员卡片最小逻辑宽度，影响总览和审计账本的响应式列数。
    pub const MEMBER_MIN_WIDTH: f32 = 220.0;
    /// 成员卡片最大列数，控制超宽窗口中的阅读密度。
    pub const MEMBER_MAX_COLUMNS: usize = 4;
    /// 出口卡片最大列数，控制宽屏 NAT 出口网格。
    pub const EXIT_MAX_COLUMNS: usize = 4;
    /// 审计明细表最小宽度，窄窗通过水平滚动保留列对齐。
    pub const TABLE_MIN_WIDTH: f32 = 760.0;
    /// 审计明细表状态列宽度，影响状态徽标空间。
    pub const TABLE_STATUS_WIDTH: f32 = 76.0;
    /// 审计明细表成员列宽度，影响成员名称空间。
    pub const TABLE_MEMBER_WIDTH: f32 = 110.0;
    /// 审计明细表流量列宽度，影响双向流量显示空间。
    pub const TABLE_TRAFFIC_WIDTH: f32 = 155.0;
    /// 审计明细表来源列宽度，影响来源 IP 显示空间。
    pub const TABLE_SOURCE_WIDTH: f32 = 125.0;
    /// 审计明细表操作列宽度，影响断开按钮空间。
    pub const TABLE_ACTION_WIDTH: f32 = 76.0;
    /// 审计明细表最小高度，保证窄窗至少显示可读的数据行。
    pub const TABLE_MIN_HEIGHT: f32 = 180.0;
    /// 演示模式每次全出口测速的增量毫秒数，影响模拟结果刷新。
    pub const DEMO_EXIT_STEP_MS: u64 = 7;
    /// 演示双跳探测样本，影响演示面板的平均延迟和样本展示。
    pub const DEMO_HOP_SAMPLES_MS: [f64; 3] = [61.2, 62.8, 63.1];
}

/// Mihomo 视图布局、列宽与演示反馈配置。
pub mod mihomo {
    /// 节点密度对应最小列宽，依次影响标准、紧凑、宽松节点网格。
    pub const NODE_WIDTH_RATIOS: [f32; 3] = [1.0, 0.8, 1.3];
    /// 节点网格最大列数，限制超宽窗口列数。
    pub const MAX_NODE_COLS: usize = 12;
    /// 表格最小高度，影响小窗连接与规则滚动区。
    pub const TABLE_MIN_HEIGHT: f32 = super::monitor::TABLE_MIN_HEIGHT;
    /// 表格视口保留高度，供页头与工具条占位。
    pub const TABLE_VIEWPORT_RESERVED: f32 = 300.0;
    /// 连接表各列最小宽度，依次为进程、目标、规则、链路、流量、操作。
    pub const CONNECTION_COL_WIDTHS: [f32; 6] = [100.0, 190.0, 120.0, 150.0, 150.0, 68.0];
    /// 规则表各列最小宽度，依次为序号、类型、匹配内容、策略。
    pub const RULE_COL_WIDTHS: [f32; 4] = [48.0, 140.0, 240.0, 140.0];
    /// 自定义测速地址输入期望宽度，影响工具栏换行。
    pub const TEST_URL_WIDTH: f32 = 340.0;
    /// 搜索输入期望宽度，影响工具栏换行。
    pub const SEARCH_WIDTH: f32 = 220.0;
    /// 演示节点测速最小值，影响模拟测速结果。
    pub const DEMO_DELAY_BASE_MS: u64 = 24;
    /// 演示节点测速跨度，影响模拟测速的差异。
    pub const DEMO_DELAY_SPREAD_MS: u64 = 280;
    /// 演示 AI 探针延迟，顺序与领域层探针定义一致。
    pub const DEMO_PROBE_DELAYS_MS: [u64; 5] = [218, 264, 241, 92, 146];
}

/// 资产、用户与入站管理表单的可调参数。
pub mod management {
    /// 服务商卡片每行上限，控制宽屏账号控制台密度。
    pub const PROVIDER_MAX_COLS: usize = 3;
    /// 流量预警百分比，控制账号流量条的橙色提醒。
    pub const TRAFFIC_WARN_PCT: f64 = nodedeck_domain::constants::TRAFFIC_WARN_PCT;
    /// 表单控件间距，影响管理页面及编辑器纵向节奏。
    pub const FORM_GAP: f32 = 6.0;
    /// 价格拖动步长，影响账号与机器价格输入。
    pub const PRICE_DRAG_SPEED: f64 = 1.0;
    /// 演示 TCP 延迟毫秒数，仅作用于演示测速结果。
    pub const DEMO_TCP_MS: f64 = 48.0;
    /// 成员名称输入宽度，影响成员快捷添加工具条。
    pub const USER_NAME_W: f32 = 150.0;
    /// Flow 输入宽度，影响成员快捷添加工具条。
    pub const USER_FLOW_W: f32 = 140.0;
    /// 证书输入可见行数，影响入站编辑器 PEM 字段高度。
    pub const PEM_ROWS: usize = 2;
}
