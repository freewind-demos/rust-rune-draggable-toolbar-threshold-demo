//! 可自由拖动的悬浮工具条：说明「为什么 3pt 的抖动仍然算点击，而 10pt 的拖动不会误点按钮」。
//! `cargo run` 打开窗口；`cargo run -- --snap a.png --scene tip --crop toolbar` 无头出图。
//!
//! 核心只有一件事：拖拽阈值由本 demo 自己判定，而不是交给框架的点击容差。

#![forbid(unsafe_code)]

use rune::tok::{self, radius, type_};
use rune::{AppSpec, Color, Cursor, Cx, Drag, El, Phase, Tx, col, el, row, text};

/// 工具条所在的画布尺寸（点）。窗口 = 画布 + 四周留白，
/// 用常量而不是运行时测量，是为了让拖动的钳制范围和测试断言都能在编译期算清楚。
const CANVAS_W: f32 = 640.0;
const CANVAS_H: f32 = 360.0;
const MARGIN: f32 = 24.0;
const WINDOW: (f32, f32) = (CANVAS_W + MARGIN * 2.0, CANVAS_H + MARGIN * 2.0);

/// 单个按钮边长、按钮间距、工具条内边距。
const BTN: f32 = 34.0;
const BTN_GAP: f32 = 2.0;
const BAR_PAD: f32 = 5.0;

/// 工具条自身尺寸：按钮一排 + 间距 + 两侧内边距。
const BAR_W: f32 = 5.0 * BTN + 4.0 * BTN_GAP + 2.0 * BAR_PAD;
const BAR_H: f32 = BTN + 2.0 * BAR_PAD;

/// 初始位置：水平居中、偏下，给上方的 tooltip 留出空间。
const START: (f32, f32) = ((CANVAS_W - BAR_W) / 2.0, CANVAS_H - BAR_H - 76.0);

/// 本 demo 唯一要验证的东西：按下后位移超过 3pt 才算拖动，否则一律当作点击。
const DRAG_THRESHOLD: f32 = 3.0;

/// tooltip 气泡的尺寸、与工具条的间距、离画布边缘的最小距离、箭头方块边长。
const TIP_W: f32 = 96.0;
const TIP_H: f32 = 28.0;
const TIP_GAP: f32 = 9.0;
const TIP_EDGE: f32 = 4.0;
const ARROW: f32 = 10.0;

/// 一个图标按钮的静态描述。只留最小标签（按钮名），不写任何说明性文字。
struct Tool {
    key: &'static str,
    name: &'static str,
}

const TOOLS: [Tool; 5] = [
    Tool { key: "tool-pen", name: "Pen" },
    Tool { key: "tool-dot", name: "Dot" },
    Tool { key: "tool-lines", name: "Lines" },
    Tool { key: "tool-plus", name: "Add" },
    Tool { key: "tool-ring", name: "Ring" },
];

struct State {
    /// 工具条左上角，画布坐标系（点）。
    pos: (f32, f32),
    /// 当前选中的按钮；再点一次同一个按钮就取消选中。
    selected: Option<usize>,
    /// 指针正悬停在哪个按钮上，决定 tooltip 属于谁。
    hover: Option<usize>,
    /// 本次按下的起点（按下时的工具条位置）。`None` 表示现在没有按着。
    press_origin: Option<(f32, f32)>,
    /// 本次按下是否已经越过 [`DRAG_THRESHOLD`] 变成拖动。
    ///
    /// 关键：这个标志在抬手后要留到同一帧稍后到达的 `on_press` 才能清，
    /// 因为框架判定「是否算点击」用的是它自己的 4pt 容差，
    /// 位移落在 3pt~4pt 之间时两边会同时触发——必须靠这个标志把点击挡回去。
    press_moved: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { pos: START, selected: None, hover: None, press_origin: None, press_moved: false }
    }
}

/// 把工具条左上角钳在画布内，让它永远拖不出去。
fn clamp_to_canvas(p: (f32, f32)) -> (f32, f32) {
    (p.0.clamp(0.0, CANVAS_W - BAR_W), p.1.clamp(0.0, CANVAS_H - BAR_H))
}

/// 所有图标按钮共用的一套拖拽逻辑。
///
/// 为什么每个按钮都要挂一遍：框架只把拖动发给「按下的那个元素」，不会冒泡，
/// 按下落在某个按钮上时工具条本身收不到拖动事件，所以共享逻辑必须落在按钮这一层。
/// 工具条自己也挂同一个函数，只为了它内边距那圈缝隙也能拖。
fn toolbar_drag(s: &mut State, d: &mut Drag) {
    match d.phase {
        Phase::Down => {
            // 记下起点：之后每次 Move 都用「起点 + 累计位移」算位置，
            // 而不是在上一帧位置上累加，避免丢帧或钳制之后产生漂移。
            s.press_origin = Some(s.pos);
            s.press_moved = false;
        }
        Phase::Move => {
            // 阈值判定只发生一次：一旦越过就锁定为拖动。
            // 否则「拖出去再拖回起点附近」会被重新判成没动过，抬手时误触发一次点击。
            if !s.press_moved && d.dx.hypot(d.dy) > DRAG_THRESHOLD {
                s.press_moved = true;
            }
            if s.press_moved {
                if let Some(origin) = s.press_origin {
                    s.pos = clamp_to_canvas((origin.0 + d.dx, origin.1 + d.dy));
                }
            }
        }
        Phase::Up => {
            // 按下结束：起点清空。`press_moved` 故意不清，留给同一帧后面的 on_press 判定。
            s.press_origin = None;
        }
    }
}

/// 光标只有「正按着且已越过阈值」才显示握手态。
///
/// 不能直接看 `press_moved`：拖动抬手时框架不会调 `on_press`，那个标志会留到下一次按下才清，
/// 直接用它会让拖动结束后光标一直停在握手势。
fn drag_cursor(s: &State) -> Cursor {
    if s.press_origin.is_some() && s.press_moved { Cursor::Grabbing } else { Cursor::Grab }
}

/// 点击/键盘激活：只有「没变成拖动」才切换选中态。
fn toolbar_press(s: &mut State, index: usize, tx: &mut Tx) {
    // 键盘 Space/Return 和辅助功能激活没有按下点，天生不可能和拖动混淆，
    // 因此不能用 `press_moved` 去挡它们（那个标志还可能是上一次鼠标拖动留下的）。
    let by_pointer = tx.press_point().is_some();
    if !(by_pointer && s.press_moved) {
        s.selected = if s.selected == Some(index) { None } else { Some(index) };
    }
    s.press_moved = false;
}

/// 用几何图形拼图标，不依赖字体里有没有对应的符号字形（内置字体只有拉丁字母，
/// 用 ✎ ★ 之类的字符会在无头渲染里变成豆腐块）。
fn glyph_box() -> El {
    el().size(16.0, 16.0)
}

fn glyph_bar(width: f32, height: f32, x: f32, y: f32, ink: Color) -> El {
    el().size(width, height).radius(height / 2.0).fill(ink).absolute(x, y)
}

fn icon(index: usize, ink: Color) -> El {
    match index {
        // 斜放的细条 = 笔
        0 => glyph_box().child(el().size(3.0, 13.0).radius(1.5).fill(ink).rotate(-std::f32::consts::FRAC_PI_4).absolute(6.5, 1.5)),
        // 实心圆点
        1 => glyph_box().child(el().size(11.0, 11.0).radius(5.5).fill(ink).absolute(2.5, 2.5)),
        // 两行文字
        2 => glyph_box().child(glyph_bar(12.0, 2.5, 2.0, 4.0, ink)).child(glyph_bar(12.0, 2.5, 2.0, 9.5, ink)),
        // 加号
        3 => glyph_box().child(glyph_bar(12.0, 2.5, 2.0, 6.75, ink)).child(glyph_bar(2.5, 12.0, 6.75, 2.0, ink)),
        // 空心圆环
        _ => glyph_box().child(el().size(11.0, 11.0).radius(5.5).border(2.0, ink).absolute(2.5, 2.5)),
    }
}

/// 一个图标按钮。返回值只有按钮本身，拖动/点击/tooltip 的规则全在这里挂接。
fn tool_button(s: &State, index: usize) -> El {
    let t = tok::theme(true);
    let tool = &TOOLS[index];
    let selected = s.selected == Some(index);
    // 选中时用强调色底 + 近白图形；未选中用次级文字色。
    let ink = if selected { t.indicator } else { t.text_secondary };
    el()
        .key(tool.key)
        .role("button")
        .label(tool.name)
        .size(BTN, BTN)
        .radius(radius::SM)
        .fill(if selected { tok::accent(0, true) } else { t.card })
        .hover(t.hover)
        .press(t.press)
        .cursor(drag_cursor(s))
        .on_drag(move |s: &mut State, d: &mut Drag, _tx: &mut Tx| toolbar_drag(s, d))
        .on_press_tx(move |s: &mut State, tx: &mut Tx| toolbar_press(s, index, tx))
        .on_hover_change(move |s: &mut State, inside: bool, _tx: &mut Tx| {
            // 只在状态真的变化时才写 state，避免每帧无谓重排。
            if inside {
                s.hover = Some(index);
            } else if s.hover == Some(index) {
                s.hover = None;
            }
        })
        .child(icon(index, ink))
}

/// 悬停气泡 + 指向箭头，返回 (箭头, 气泡)。
///
/// 箭头必须真实指向被悬停的按钮中心：气泡被画布边缘挤偏时，
/// 箭头在气泡内部横向偏移来补偿，而不是跟着气泡一起偏。
fn tooltip(s: &State, index: usize) -> (El, El) {
    let t = tok::theme(true);
    let button_cx = s.pos.0 + BAR_PAD + index as f32 * (BTN + BTN_GAP) + BTN / 2.0;

    // 默认放上方：上方放不下就翻到工具条下面，箭头换到气泡的另一条边。
    let (bubble_top, arrow_below) = if s.pos.1 - TIP_GAP - TIP_H >= TIP_EDGE {
        (s.pos.1 - TIP_GAP - TIP_H, true)
    } else {
        (s.pos.1 + BAR_H + TIP_GAP, false)
    };
    let bubble_left = (button_cx - TIP_W / 2.0).clamp(TIP_EDGE, CANVAS_W - TIP_W - TIP_EDGE);
    let arrow_cx = (button_cx - bubble_left).clamp(ARROW, TIP_W - ARROW);

    // 旋转 45° 的小方块 = 箭头：中心压在气泡那条边上，露出的半个角就是尾巴。
    let arrow_top = if arrow_below { bubble_top + TIP_H } else { bubble_top };
    let arrow = el()
        .key("tip-arrow")
        .size(ARROW, ARROW)
        .radius(1.0)
        .rotate(std::f32::consts::FRAC_PI_4)
        .fill(t.text)
        .absolute(bubble_left + arrow_cx - ARROW / 2.0, arrow_top - ARROW / 2.0);

    // 气泡用反转色（浅底深字），在任何位置都跳得出来。
    let bubble = col()
        .key("tip")
        .absolute(bubble_left, bubble_top)
        .size(TIP_W, TIP_H)
        .center()
        .radius(radius::SM)
        .fill(t.text)
        .shadow(4.0, 12.0, t.shadow)
        .child(text(TOOLS[index].name).font(type_::LABEL).color(t.bg));

    (arrow, bubble)
}

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let t = tok::theme(true);

    let mut toolbar = row()
        .key("toolbar")
        .absolute(s.pos.0, s.pos.1)
        .size(BAR_W, BAR_H)
        .padding(BAR_PAD)
        .gap(BTN_GAP)
        .radius(radius::LG + 2.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(10.0, 26.0, t.shadow)
        .cursor(drag_cursor(s))
        // 工具条自己的内边距区域也能拖：否则按钮之间那几像素的缝按下去毫无反应。
        // 框架只把拖动发给「按下的那个元素」，所以按在按钮上时这里不会被额外触发。
        .on_drag(move |s: &mut State, d: &mut Drag, _tx: &mut Tx| toolbar_drag(s, d));
    for index in 0..TOOLS.len() {
        toolbar = toolbar.child(tool_button(s, index));
    }

    // 画布：工具条的可拖动范围就是这个矩形，钳制用的常量与它同源。
    let mut canvas = el()
        .key("canvas")
        .size(CANVAS_W, CANVAS_H)
        .radius(radius::LG)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(toolbar);

    // tooltip 排在工具条之后绘制，才能盖在工具条上方；按着的时候不显示，
    // 免得拖动途中气泡跟着乱飞。
    if let Some(index) = s.hover.filter(|&i| i < TOOLS.len() && s.press_origin.is_none()) {
        let (arrow, bubble) = tooltip(s, index);
        // 箭头先画、气泡后画：气泡实心不透明，正好盖掉箭头落在气泡里的那一半。
        canvas = canvas.child(arrow).child(bubble);
    }

    col().w_full().h_full().center().fill(t.bg).child(canvas)
}

fn main() {
    rune::run(AppSpec::<State> {
        // 无头出图用：不需要真的移动指针，直接用场景把状态摆出来。
        // `flip` 把工具条顶到画布上边缘：上方放不下气泡，箭头应该翻到气泡上边指向按钮。
        scenes: &[
            ("tip", |s| {
                s.selected = Some(0);
                s.hover = Some(2);
            }),
            ("flip", |s| {
                s.pos.1 = 0.0;
                s.hover = Some(1);
            }),
        ],
        ..AppSpec::new("Draggable Toolbar", WINDOW, State::default, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// 起一个无窗口的 Runtime：真跑布局与输入路由，只是不出图。
    fn app() -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, WINDOW, Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt
    }

    #[test]
    fn one_point_jitter_is_still_a_click() {
        let mut rt = app();
        let (x, y) = rt.find("tool-lines").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        // 手抖 1pt：远小于 3pt 阈值。
        rt.pointer_move(x + 1.0, y);
        rt.pointer_up(x + 1.0, y);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, Some(2), "抖动不该吞掉点击");
        assert_eq!(rt.state.pos, START, "抖动不该移动工具条");
    }

    #[test]
    fn ten_point_travel_moves_the_bar_and_swallows_the_click() {
        let mut rt = app();
        let (x, y) = rt.find("tool-lines").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 10.0, y + 2.0);
        rt.pointer_up(x + 10.0, y + 2.0);
        rt.frame(0.0);
        assert_eq!(rt.state.pos, (START.0 + 10.0, START.1 + 2.0), "越过阈值就该跟着指针走");
        assert_eq!(rt.state.selected, None, "拖动不该顺带点中按钮");
    }

    #[test]
    fn travel_between_the_3pt_threshold_and_the_4pt_click_slop_moves_without_clicking() {
        // 这是本 demo 的关键区间：3.5pt 已过我们自己的阈值（工具条要动），
        // 但没过框架的 4pt 点击容差（框架仍会补一次 on_press），
        // 必须靠 press_moved 把那次点击挡掉，否则「拖一点」会连带切换选中态。
        let mut rt = app();
        let (x, y) = rt.find("tool-lines").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 3.5, y);
        rt.pointer_up(x + 3.5, y);
        rt.frame(0.0);
        assert_eq!(rt.state.pos.0, START.0 + 3.5, "3.5pt 已越过 3pt 阈值");
        assert_eq!(rt.state.selected, None, "同一次手势只能算拖动，不能又算点击");
    }

    #[test]
    fn the_bar_is_clamped_inside_the_canvas() {
        let mut rt = app();
        let (x, y) = rt.find("tool-pen").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        // 拖出画布右下角：位置钳制在 (CANVAS - BAR) 上，不会被拖没。
        rt.pointer_move(x + 2000.0, y + 2000.0);
        rt.pointer_up(x + 2000.0, y + 2000.0);
        rt.frame(0.0);
        assert_eq!(rt.state.pos, (CANVAS_W - BAR_W, CANVAS_H - BAR_H));
    }

    #[test]
    fn the_bar_padding_drags_too() {
        let mut rt = app();
        let [x, y, _, h] = rt.presented("toolbar").unwrap().0;
        // 工具条左边缘往内 2pt 是内边距（按钮从 5pt 才开始），这里也是可拖区域。
        let (px, py) = (x + 2.0, y + h / 2.0);
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_move(px + 12.0, py);
        rt.pointer_up(px + 12.0, py);
        rt.frame(0.0);
        assert_eq!(rt.state.pos.0, START.0 + 12.0, "内边距也能把工具条拖走");
        assert_eq!(rt.state.selected, None, "内边距不是按钮，不该切换选中态");
    }

    #[test]
    fn hovering_an_icon_shows_its_tooltip_and_leaving_hides_it() {
        let mut rt = app();
        assert!(rt.find("tip").is_none(), "没悬停时不该有气泡");
        let (x, y) = rt.find("tool-plus").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.hover, Some(3));
        assert!(rt.find("tip-arrow").is_some(), "气泡必须带指向箭头");
        // 移到画布空白处：指针离开按钮，气泡收起。
        rt.pointer_move(4.0, 4.0);
        rt.frame(0.0);
        assert_eq!(rt.state.hover, None);
        assert!(rt.find("tip").is_none());
    }
}
