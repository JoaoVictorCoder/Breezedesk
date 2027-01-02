//! What the editor knows about each setting: a friendly name, a hint, the
//! group it is shown in, the kind of control that edits it and Breezedesk's
//! default when the file does not set it (see src/config.rs).
//!
//! Settings the editor does not know are still shown (under "Advanced") and
//! edited as plain values, so nothing a widget file can do is hidden.

use crate::i18n::t;
use toml_edit::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    /// What the element shows (text, data, image...).
    Content,
    Layout,
    Look,
    /// Clicks, scrolling and hover.
    Interaction,
    Advanced,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Content => t("Conteúdo", "Content"),
            Group::Layout => t("Posição e tamanho", "Position and size"),
            Group::Look => t("Aparência", "Appearance"),
            Group::Interaction => t("Ao clicar / passar o mouse", "Clicks and hover"),
            Group::Advanced => t("Avançado", "Advanced"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Int,
    Float,
    Bool,
    Color,
    /// Text that can contain `{expressions}`: gets an "Insert data" menu.
    Template,
    /// Plain text (names, URLs...).
    Plain,
    /// A number or an expression (`value`): gets a list of data sources.
    Data,
    /// An expression edited as text (`visible`, `rotate`, `min`...), or a number.
    Expr,
    /// on_click & co: gets a list of common actions.
    Action,
    /// Fixed choices: (value, Portuguese, English).
    Choice(&'static [(&'static str, &'static str, &'static str)]),
    /// 0-255 shown as 0-100 %.
    Opacity255,
    /// 0-1 shown as 0-100 %.
    Opacity1,
    /// Milliseconds shown as seconds.
    Millis,
    /// A file, with a "Browse..." button. The list is the file extensions.
    File(&'static [&'static str]),
    Font,
}

/// Where a table is in the widget file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ctx<'a> {
    Widget,
    Background,
    Web,
    Element(&'a str),
}

pub struct Field {
    pub label: &'static str,
    pub help: &'static str,
    pub group: Group,
    pub kind: Kind,
    /// Must stay in the file (no "reset" button).
    pub required: bool,
}

const Z: &[(&str, &str, &str)] = &[
    ("bottom", "Na área de trabalho (atrás das janelas)", "On the desktop (behind windows)"),
    ("normal", "Como uma janela normal", "Like a normal window"),
    ("top", "Sempre na frente", "Always on top"),
];
const ALIGN: &[(&str, &str, &str)] = &[("left", "Esquerda", "Left"), ("center", "Centro", "Center"), ("right", "Direita", "Right")];
const BLUR: &[(&str, &str, &str)] = &[
    ("none", "Nenhum", "None"),
    ("blur", "Desfocar o que está atrás", "Blur what is behind"),
    ("acrylic", "Acrílico (Windows)", "Acrylic (Windows)"),
];
const FORMAT: &[(&str, &str, &str)] = &[("json", "JSON (APIs)", "JSON (APIs)"), ("rss", "RSS / Atom (notícias)", "RSS / Atom (news)"), ("text", "Texto puro", "Plain text")];
pub const IMAGES: &[&str] = &["png", "jpg", "jpeg", "bmp", "ico"];
pub const FONTS: &[&str] = &["ttf", "otf", "ttc"];
const SCRIPTS: &[&str] = &["lua"];

fn f(label: &'static str, help: &'static str, group: Group, kind: Kind) -> Field {
    Field { label, help, group, kind, required: false }
}

fn req(mut fl: Field) -> Field {
    fl.required = true;
    fl
}

/// Everything the editor knows about `key` in this place. None for unknown keys.
pub fn info(ctx: Ctx, key: &str) -> Option<Field> {
    use Group::*;
    use Kind::*;
    let el = match ctx {
        Ctx::Element(t) => t,
        _ => "",
    };
    if !key_applies(ctx, el, key) {
        return None;
    }
    Some(match (ctx, key) {
        // ---------------------------------------------------------- widget
        (Ctx::Widget, "name") => req(f(t("Nome", "Name"), t("Nome único do widget. Aparece no menu do Breezedesk.", "Unique name of the widget. Shown in Breezedesk's menu."), Content, Plain)),
        (Ctx::Widget, "enabled") => f(t("Ligado", "On"), t("Desligado, o widget não aparece na área de trabalho.", "When off, the widget is not shown on the desktop."), Advanced, Bool),
        (Ctx::Widget, "update_ms") => f(t("Atualizar a cada", "Update every"), t("De quanto em quanto tempo os dados são atualizados. 1 s serve para quase tudo; valores menores gastam mais CPU.", "How often data is refreshed. 1 s is fine for almost everything; smaller values use more CPU."), Content, Millis),
        (Ctx::Widget, "x") => f(t("Posição horizontal", "Horizontal position"), t("Distância da borda esquerda da tela, em pixels. Você também pode arrastar o widget na área de trabalho.", "Distance from the left edge of the screen, in pixels. You can also drag the widget on the desktop."), Layout, Int),
        (Ctx::Widget, "y") => f(t("Posição vertical", "Vertical position"), t("Distância do topo da tela, em pixels.", "Distance from the top of the screen, in pixels."), Layout, Int),
        (Ctx::Widget, "width") => req(f(t("Largura", "Width"), t("Largura do widget, em pixels.", "Width of the widget, in pixels."), Layout, Int)),
        (Ctx::Widget, "height") => req(f(t("Altura", "Height"), t("Altura do widget, em pixels.", "Height of the widget, in pixels."), Layout, Int)),
        (Ctx::Widget, "scale") => f(t("Zoom", "Zoom"), t("Aumenta ou diminui o widget inteiro (1 = tamanho normal).", "Makes the whole widget bigger or smaller (1 = normal size)."), Layout, Float),
        (Ctx::Widget, "opacity") => f(t("Opacidade", "Opacity"), t("100% = totalmente visível.", "100% = fully visible."), Look, Opacity255),
        (Ctx::Widget, "hover_opacity") => f(t("Opacidade com o mouse em cima", "Opacity on hover"), t("Opacidade enquanto o mouse está sobre o widget.", "Opacity while the mouse is over the widget."), Interaction, Opacity255),
        (Ctx::Widget, "z") => f(t("Camada", "Layer"), t("Onde o widget fica em relação às janelas abertas.", "Where the widget sits relative to open windows."), Look, Choice(Z)),
        (Ctx::Widget, "font") => f(t("Fonte", "Font"), t("Fonte usada pelos textos. Pode ser um arquivo de fonte ou o nome de uma fonte instalada.", "Font used by the texts. A font file or the name of an installed font."), Look, Font),
        (Ctx::Widget, "draggable") => f(t("Pode ser arrastado", "Can be dragged"), t("Permite mover o widget com o mouse.", "Lets you move the widget with the mouse."), Interaction, Bool),
        (Ctx::Widget, "click_through") => f(t("Cliques atravessam", "Click-through"), t("O mouse ignora o widget e clica no que está atrás dele.", "The mouse ignores the widget and clicks what is behind it."), Interaction, Bool),
        (Ctx::Widget, "script") => f(t("Script Lua", "Lua script"), t("Script LuaJIT opcional, para lógica que os campos não conseguem expressar.", "Optional LuaJIT script, for logic the fields can't express."), Advanced, File(SCRIPTS)),

        // ---------------------------------------------------------- background
        (Ctx::Background, "color") => f(t("Cor", "Color"), t("Cor do fundo. A transparência (alfa) deixa ver a área de trabalho.", "Background color. Its transparency (alpha) lets the desktop show through."), Look, Color),
        (Ctx::Background, "radius") => f(t("Arredondamento dos cantos", "Corner rounding"), "", Look, Float),
        (Ctx::Background, "border") => f(t("Cor da borda", "Border color"), "", Look, Color),
        (Ctx::Background, "border_width") => f(t("Espessura da borda", "Border width"), "", Look, Float),
        (Ctx::Background, "blur") => f(t("Efeito de vidro", "Glass effect"), t("Desfoca o que está atrás do widget.", "Blurs what is behind the widget."), Look, Choice(BLUR)),

        // ---------------------------------------------------------- web
        (Ctx::Web, "name") => req(f(t("Nome", "Name"), t("Use este nome nos textos: {nome.campo}.", "Use this name in texts: {name.field}."), Content, Plain)),
        (Ctx::Web, "url") => req(f(t("Endereço (URL)", "Address (URL)"), t("Endereço de onde os dados são baixados.", "Address the data is downloaded from."), Content, Template)),
        (Ctx::Web, "interval") => f(t("Baixar a cada (segundos)", "Download every (seconds)"), "", Content, Int),
        (Ctx::Web, "format") => f(t("Formato", "Format"), "", Content, Choice(FORMAT)),

        // ---------------------------------------------------------- elements
        (Ctx::Element(_), "type") => req(f(t("Tipo", "Type"), "", Content, Plain)),
        (Ctx::Element("ring"), "x") => req(f(t("Centro, horizontal", "Center, horizontal"), t("Posição do centro do medidor, a partir da esquerda do widget.", "Position of the gauge's center, from the widget's left edge."), Layout, Float)),
        (Ctx::Element("ring"), "y") => req(f(t("Centro, vertical", "Center, vertical"), t("Posição do centro do medidor, a partir do topo do widget.", "Position of the gauge's center, from the widget's top."), Layout, Float)),
        (Ctx::Element(_), "x") => req(f(t("Posição horizontal", "Horizontal position"), t("Distância da borda esquerda do widget, em pixels.", "Distance from the widget's left edge, in pixels."), Layout, Float)),
        (Ctx::Element(_), "y") => req(f(t("Posição vertical", "Vertical position"), t("Distância do topo do widget, em pixels.", "Distance from the widget's top, in pixels."), Layout, Float)),
        (Ctx::Element("image"), "w") => f(t("Largura", "Width"), t("Sem largura, a imagem usa o tamanho original.", "Without a width, the image keeps its own size."), Layout, Float),
        (Ctx::Element("image"), "h") => f(t("Altura", "Height"), "", Layout, Float),
        (Ctx::Element(_), "w") => req(f(t("Largura", "Width"), "", Layout, Float)),
        (Ctx::Element(_), "h") => req(f(t("Altura", "Height"), "", Layout, Float)),
        (Ctx::Element("ring"), "radius") => req(f(t("Raio (tamanho)", "Radius (size)"), "", Layout, Float)),
        (Ctx::Element(_), "radius") => f(t("Arredondamento dos cantos", "Corner rounding"), "", Look, Float),
        (Ctx::Element(_), "thickness") => f(t("Espessura", "Thickness"), "", Look, Float),
        (Ctx::Element(_), "text") => req(f(t("Texto", "Text"), t("Escreva o texto. Use \"Inserir dado\" para mostrar hora, CPU, música...", "Type the text. Use \"Insert data\" to show the time, CPU, music..."), Content, Template)),
        (Ctx::Element(_), "value") => req(f(t("Mostrar", "Shows"), t("O dado que o elemento mostra. Escolha da lista ou escreva uma expressão.", "The data the element shows. Pick from the list or write an expression."), Content, Data)),
        (Ctx::Element(_), "min") => f(t("Valor mínimo", "Minimum value"), t("Valor que deixa o elemento vazio.", "Value at which the element is empty."), Advanced, Expr),
        (Ctx::Element(_), "max") => f(t("Valor máximo", "Maximum value"), t("Valor que deixa o elemento cheio (100 para porcentagens).", "Value at which the element is full (100 for percentages)."), Content, Expr),
        (Ctx::Element("input"), "variable") => req(f(t("Variável", "Variable"), t("Nome que guarda o texto digitado. Use {nome} em outros textos para mostrá-lo.", "Name that holds the typed text. Use {name} in other texts to show it."), Content, Plain)),
        (Ctx::Element("input"), "placeholder") => f(t("Dica (campo vazio)", "Hint (empty field)"), t("Texto apagado mostrado enquanto o campo está vazio.", "Faint text shown while the field is empty."), Content, Template),
        (Ctx::Element("input"), "save") => f(t("Lembrar o texto", "Remember the text"), t("Guarda o que foi digitado mesmo depois de fechar o Breezedesk.", "Keeps what was typed even after Breezedesk is closed."), Content, Bool),
        (Ctx::Element("input"), "max_length") => f(t("Máximo de caracteres", "Maximum characters"), "", Advanced, Int),
        (Ctx::Element("input"), "on_submit") => f(t("Ao apertar Enter", "On Enter"), t("Ação executada quando você aperta Enter no campo.", "Action run when you press Enter in the field."), Interaction, Action),
        (Ctx::Element("input"), "color") => f(t("Cor do texto", "Text color"), "", Look, Color),
        (Ctx::Element("input"), "placeholder_color") => f(t("Cor da dica", "Hint color"), "", Look, Color),
        (Ctx::Element("input"), "background") => f(t("Cor do fundo", "Background color"), "", Look, Color),
        (Ctx::Element("input"), "focus_color") => f(t("Destaque ao digitar", "Highlight while typing"), t("Cor da borda e do cursor enquanto você digita.", "Color of the border and the caret while you type."), Look, Color),
        (Ctx::Element("calendar"), "size") => f(t("Tamanho do texto", "Text size"), "", Look, Float),
        (Ctx::Element(_), "size") => f(t("Tamanho do texto", "Text size"), "", Look, Float),
        (Ctx::Element("bar" | "ring"), "color") => f(t("Cor do preenchimento", "Fill color"), "", Look, Color),
        (Ctx::Element("graph"), "color") => f(t("Cor da linha", "Line color"), "", Look, Color),
        (Ctx::Element("calendar"), "color") => f(t("Cor dos dias", "Day color"), "", Look, Color),
        (Ctx::Element("path"), "d") => req(f(t("Desenho", "Drawing"), t("Pontos e curvas, como o \"d\" de um path SVG. Mais fácil: dois cliques na forma para editar os pontos.", "Points and curves, like the \"d\" of an SVG path. Easier: double-click the shape to edit its points."), Advanced, Plain)),
        (Ctx::Element("path"), "color") => f(t("Preenchimento", "Fill"), "", Look, Color),
        (Ctx::Element("path"), "border") => f(t("Cor da linha", "Line color"), "", Look, Color),
        (Ctx::Element("path"), "border_width") => f(t("Espessura da linha", "Line width"), "", Look, Float),
        (Ctx::Element(_), "name") => f(t("Nome na lista de camadas", "Name in the layers list"), t("Só para você se achar no editor: não aparece no widget.", "Just to find your way in the editor: not shown in the widget."), Advanced, Plain),
        (Ctx::Element(_), "locked") => f(t("Travado no editor", "Locked in the editor"), t("O mouse não seleciona nem move este elemento no desenho.", "The mouse does not select or move this element in the picture."), Advanced, Bool),
        (Ctx::Element("rect"), "color") => req(f(t("Cor", "Color"), "", Look, Color)),
        (Ctx::Element(_), "color") => f(t("Cor", "Color"), "", Look, Color),
        (Ctx::Element(_), "background") => f(t("Cor do trilho", "Track color"), t("Cor da parte vazia.", "Color of the empty part."), Look, Color),
        (Ctx::Element(_), "fill") => f(t("Preenchimento abaixo da linha", "Fill below the line"), "", Look, Color),
        (Ctx::Element(_), "border") => f(t("Cor da borda", "Border color"), "", Look, Color),
        (Ctx::Element(_), "border_width") => f(t("Espessura da borda", "Border width"), "", Look, Float),
        (Ctx::Element(_), "align") => f(t("Alinhamento", "Alignment"), t("Com \"Centro\", a posição horizontal é o meio do texto.", "With \"Center\", the horizontal position is the middle of the text."), Look, Choice(ALIGN)),
        (Ctx::Element(_), "font") => f(t("Fonte", "Font"), t("Fonte só deste texto (senão usa a do widget).", "Font for this text only (otherwise the widget's)."), Advanced, Font),
        (Ctx::Element(_), "bold") => f(t("Negrito", "Bold"), "", Look, Bool),
        (Ctx::Element(_), "italic") => f(t("Itálico", "Italic"), "", Look, Bool),
        (Ctx::Element(_), "wrap") => f(t("Quebrar linha na largura", "Wrap at width"), t("Quebra linhas mais largas que isto (pixels).", "Wraps lines wider than this (pixels)."), Advanced, Float),
        (Ctx::Element(_), "max_lines") => f(t("Máximo de linhas", "Maximum lines"), "", Advanced, Int),
        (Ctx::Element(_), "vertical") => f(t("Vertical", "Vertical"), t("A barra enche de baixo para cima.", "The bar fills from bottom to top."), Look, Bool),
        (Ctx::Element(_), "line_width") => f(t("Espessura da linha", "Line width"), "", Look, Float),
        (Ctx::Element(_), "step") => f(t("Espaço entre pontos", "Space between points"), t("Pixels entre cada medição do gráfico.", "Pixels between the graph's samples."), Advanced, Float),
        (Ctx::Element(_), "start") => f(t("Ângulo inicial", "Start angle"), t("-90 = começa no topo.", "-90 = starts at the top."), Advanced, Float),
        (Ctx::Element(_), "sweep") => f(t("Tamanho do arco (graus)", "Arc size (degrees)"), t("360 = círculo completo, 180 = meio círculo.", "360 = full circle, 180 = half circle."), Look, Float),
        (Ctx::Element(_), "round_caps") => f(t("Pontas arredondadas", "Round ends"), "", Look, Bool),
        (Ctx::Element(_), "path") => req(f(t("Imagem", "Image"), t("Arquivo de imagem (PNG, JPG, BMP, ICO). Use {media_cover} para a capa da música.", "Image file (PNG, JPG, BMP, ICO). Use {media_cover} for the music cover."), Content, File(IMAGES))),
        (Ctx::Element(_), "hover_path") => f(t("Imagem com o mouse em cima", "Image on hover"), "", Interaction, File(IMAGES)),
        (Ctx::Element("image"), "opacity") => f(t("Opacidade", "Opacity"), "", Look, Opacity1),
        (Ctx::Element(_), "bars") => f(t("Número de barras", "Number of bars"), "", Content, Int),
        (Ctx::Element(_), "gap") => f(t("Espaço entre barras", "Space between bars"), "", Look, Float),
        (Ctx::Element(_), "dim_color") => f(t("Cor dos dias da semana", "Weekday color"), t("Também usada nos dias de outros meses.", "Also used for days of other months."), Look, Color),
        (Ctx::Element(_), "today_color") => f(t("Destaque de hoje", "Today's highlight"), "", Look, Color),
        (Ctx::Element(_), "today_text") => f(t("Texto de hoje", "Today's text"), "", Look, Color),
        (Ctx::Element(_), "header") => f(t("Mostrar mês e ano", "Show month and year"), "", Content, Bool),
        (Ctx::Element(_), "monday_first") => f(t("Semana começa na segunda", "Week starts on Monday"), "", Content, Bool),
        (Ctx::Element(_), "offset") => f(t("Deslocamento de meses", "Month offset"), t("Meses a partir do atual (pode ser uma expressão).", "Months from the current one (can be an expression)."), Advanced, Expr),
        (Ctx::Element(_), "visible") => f(t("Visível quando", "Visible when"), t("Expressão: o elemento só aparece quando ela é verdadeira (ex.: media_active).", "Expression: the element is only drawn while it is true (e.g. media_active)."), Advanced, Expr),
        (Ctx::Element(_), "on_click") => f(t("Ao clicar", "On click"), "", Interaction, Action),
        (Ctx::Element(_), "on_right_click") => f(t("Ao clicar com o botão direito", "On right click"), "", Interaction, Action),
        (Ctx::Element(_), "on_middle_click") => f(t("Ao clicar com o botão do meio", "On middle click"), "", Interaction, Action),
        (Ctx::Element(_), "on_scroll_up") => f(t("Ao rolar para cima", "On scroll up"), "", Interaction, Action),
        (Ctx::Element(_), "on_scroll_down") => f(t("Ao rolar para baixo", "On scroll down"), "", Interaction, Action),
        (Ctx::Element(_), "hover_color") => f(t("Cor com o mouse em cima", "Color on hover"), "", Interaction, Color),
        (Ctx::Element(_), "rotate") => f(t("Rotação (graus)", "Rotation (degrees)"), t("Pode ser uma expressão, ex.: second * 6.", "Can be an expression, e.g. second * 6."), Advanced, Expr),
        (Ctx::Element(_), "rotate_center") => f(t("Centro da rotação", "Rotation center"), t("[x, y] em pixels do widget.", "[x, y] in widget pixels."), Advanced, Plain),
        (Ctx::Element(_), "animate") => f(t("Animação suave (ms)", "Smooth animation (ms)"), t("Barras e medidores deslizam até o novo valor neste tempo. 0 = sem animação.", "Bars and gauges slide to new values over this time. 0 = no animation."), Advanced, Int),
        _ => return None,
    })
}

fn key_applies(ctx: Ctx, el: &str, key: &str) -> bool {
    match ctx {
        Ctx::Widget => WIDGET_KEYS.contains(&key),
        Ctx::Background => BACKGROUND_KEYS.contains(&key),
        Ctx::Web => WEB_KEYS.contains(&key),
        Ctx::Element(_) => key == "type" || type_keys(el).contains(&key) || COMMON_KEYS.contains(&key),
    }
}

pub const WIDGET_KEYS: &[&str] = &[
    "name", "update_ms", "x", "y", "width", "height", "scale", "opacity", "z", "font", "hover_opacity", "draggable",
    "click_through", "enabled", "script",
];
pub const BACKGROUND_KEYS: &[&str] = &["color", "radius", "border", "border_width", "blur"];
pub const WEB_KEYS: &[&str] = &["name", "url", "interval", "format"];
pub const COMMON_KEYS: &[&str] = &[
    "on_click", "on_right_click", "on_middle_click", "on_scroll_up", "on_scroll_down", "hover_color", "visible", "rotate",
    "rotate_center", "animate", "name", "locked",
];

/// The settings of each element type, in display order.
pub fn type_keys(t: &str) -> &'static [&'static str] {
    match t {
        "text" => &["text", "x", "y", "size", "color", "align", "bold", "italic", "font", "wrap", "max_lines"],
        "rect" => &["x", "y", "w", "h", "color", "radius", "border", "border_width"],
        "path" => &["d", "x", "y", "color", "border", "border_width"],
        "bar" => &["value", "max", "x", "y", "w", "h", "color", "background", "radius", "vertical", "min"],
        "graph" => &["value", "max", "x", "y", "w", "h", "color", "fill", "line_width", "min", "step"],
        "ring" => &["value", "max", "x", "y", "radius", "thickness", "color", "background", "sweep", "round_caps", "min", "start"],
        "image" => &["path", "x", "y", "w", "h", "radius", "opacity", "hover_path"],
        "spectrum" => &["bars", "x", "y", "w", "h", "color", "gap", "radius"],
        "input" => &[
            "variable", "placeholder", "save", "x", "y", "w", "h", "size", "color", "placeholder_color", "background", "radius",
            "border", "focus_color", "border_width", "on_submit", "max_length",
        ],
        "calendar" => &[
            "header", "monday_first", "x", "y", "w", "h", "size", "color", "dim_color", "today_color", "today_text", "offset",
        ],
        _ => &[],
    }
}

/// Breezedesk's value when the file leaves the key out (None: the key is optional
/// and has no value, e.g. a border).
pub fn engine_default(ctx: Ctx, key: &str) -> Option<Value> {
    let white = || Value::from("#FFFFFF");
    let track = || Value::from("#FFFFFF28");
    Some(match (ctx, key) {
        (Ctx::Widget, "enabled" | "draggable") => true.into(),
        (Ctx::Widget, "click_through") => false.into(),
        (Ctx::Widget, "x" | "y") => 0i64.into(),
        (Ctx::Widget, "update_ms") => 1000i64.into(),
        (Ctx::Widget, "z") => "bottom".into(),
        (Ctx::Widget, "opacity") => 255i64.into(),
        (Ctx::Widget, "scale") => 1.0.into(),
        (Ctx::Background, "color") => "#101018C0".into(),
        (Ctx::Background, "radius") => 0i64.into(),
        (Ctx::Background, "border_width") => 1i64.into(),
        (Ctx::Background, "blur") => "none".into(),
        (Ctx::Web, "interval") => 600i64.into(),
        (Ctx::Web, "format") => "json".into(),
        (Ctx::Element(t), k) => match (t, k) {
            ("text" | "calendar" | "input", "size") => 14i64.into(),
            ("rect", "radius") | ("bar" | "image" | "spectrum" | "input", "radius") => 0i64.into(),
            ("rect" | "input" | "path", "border_width") => 1i64.into(),
            ("text" | "bar" | "graph" | "ring" | "spectrum" | "calendar" | "input", "color") => white(),
            ("calendar", "today_text") => white(),
            ("text", "align") => "left".into(),
            ("text", "bold" | "italic") | ("bar", "vertical") | ("calendar", "monday_first") | ("input", "save") => false.into(),
            ("bar" | "graph" | "ring", "min") => 0i64.into(),
            ("bar" | "graph" | "ring", "max") => 100i64.into(),
            ("bar" | "ring", "background") => track(),
            ("graph", "line_width") => 1i64.into(),
            ("graph", "step") => 3i64.into(),
            ("ring", "thickness") => 6i64.into(),
            ("ring", "start") => (-90i64).into(),
            ("ring", "sweep") => 360i64.into(),
            ("ring", "round_caps") | ("calendar", "header") => true.into(),
            ("image", "opacity") => 1.0.into(),
            ("spectrum", "bars") => 32i64.into(),
            ("spectrum", "gap") => 2i64.into(),
            ("input", "placeholder_color") => "#FFFFFF6E".into(),
            ("input", "background") => "#FFFFFF14".into(),
            ("input", "focus_color") => "#5AC8FA".into(),
            ("input", "max_length") => 200i64.into(),
            ("calendar", "dim_color") => "#FFFFFF6E".into(),
            ("calendar", "today_color") => "#5AC8FA".into(),
            ("calendar", "offset") => 0i64.into(),
            (_, "animate") => 0i64.into(),
            (_, "locked") => false.into(),
            _ => return None,
        },
        _ => return None,
    })
}

/// Value for a key that is added by hand and has no engine default.
pub fn starter_value(key: &str, kind: Kind) -> Value {
    match kind {
        Kind::Bool => true.into(),
        Kind::Color => "#FFFFFF".into(),
        Kind::Opacity255 => 255i64.into(),
        Kind::Opacity1 => 1.0.into(),
        Kind::Millis => 1000i64.into(),
        Kind::Action => "".into(),
        Kind::Font => if cfg!(windows) { "C:/Windows/Fonts/segoeui.ttf" } else { "Noto Sans" }.into(),
        Kind::Choice(c) => c[0].0.into(),
        Kind::File(_) => "".into(),
        _ => match key {
            "rotate_center" => {
                let mut a = toml_edit::Array::new();
                a.push(0i64);
                a.push(0i64);
                Value::Array(a)
            }
            "visible" => "true".into(),
            "rotate" => 0i64.into(),
            "wrap" | "w" | "h" => 100i64.into(),
            "max_lines" => 2i64.into(),
            "animate" => 300i64.into(),
            "text" => t("Texto", "Text").into(),
            "value" => "cpu".into(),
            "url" => "https://".into(),
            "name" => "data".into(),
            "variable" => "note".into(),
            _ if kind == Kind::Template => "".into(),
            _ => 0i64.into(),
        },
    }
}

// ------------------------------------------------------------------ lists

/// Data for bars, graphs and gauges: (expression, Portuguese, English).
pub const DATA: &[(&str, &str, &str)] = &[
    ("cpu", "Uso da CPU (%)", "CPU usage (%)"),
    ("ram", "Uso da memória RAM (%)", "RAM usage (%)"),
    ("gpu", "Uso da placa de vídeo (%)", "GPU usage (%)"),
    ("gpu_mem", "Memória de vídeo (%)", "Video memory (%)"),
    ("disk", "Disco usado (%)", "Disk used (%)"),
    ("cpu_temp", "Temperatura da CPU (°C)", "CPU temperature (°C)"),
    ("gpu_temp", "Temperatura da GPU (°C)", "GPU temperature (°C)"),
    ("battery", "Bateria (%)", "Battery (%)"),
    ("audio_level", "Volume do som tocando (0-100)", "Sound level playing (0-100)"),
    ("media_progress", "Progresso da música (%)", "Song progress (%)"),
    ("second * 100 / 60", "Segundos do minuto", "Seconds of the minute"),
];

/// Pieces of text for "Insert data": (text to insert, Portuguese, English).
pub const INSERTS: &[(&str, &str, &str)] = &[
    ("{time('%H:%M')}", "Hora (14:30)", "Time (14:30)"),
    ("{time('%H:%M:%S')}", "Hora com segundos", "Time with seconds"),
    ("{time('%d/%m/%Y')}", "Data (31/12/2026)", "Date (31/12/2026)"),
    ("{time('%A')}", "Dia da semana", "Weekday"),
    ("{time('%B')}", "Mês", "Month"),
    ("{cpu}%", "Uso da CPU", "CPU usage"),
    ("{ram}%", "Uso da RAM", "RAM usage"),
    ("{ram_used} / {ram_total} GB", "RAM usada / total", "RAM used / total"),
    ("{gpu}%", "Uso da GPU", "GPU usage"),
    ("{default(cpu_temp, '-')}°C", "Temperatura da CPU", "CPU temperature"),
    ("{default(gpu_temp, '-')}°C", "Temperatura da GPU", "GPU temperature"),
    ("{disk}%", "Disco usado", "Disk used"),
    ("↓ {net_down}  ↑ {net_up}", "Velocidade da internet", "Network speed"),
    ("{battery}%", "Bateria", "Battery"),
    ("{media_title}", "Música: título", "Music: title"),
    ("{media_artist}", "Música: artista", "Music: artist"),
    ("{uptime}", "Tempo ligado", "Uptime"),
    ("{ping('1.1.1.1')} ms", "Ping", "Ping"),
];

/// Common actions: (action, Portuguese, English, needs an argument typed after it).
pub const ACTIONS: &[(&str, &str, &str)] = &[
    ("https://", "Abrir um site", "Open a website"),
    ("!media:playpause", "Música: tocar / pausar", "Music: play / pause"),
    ("!media:next", "Música: próxima", "Music: next"),
    ("!media:prev", "Música: anterior", "Music: previous"),
    ("!volume:up", "Volume: aumentar", "Volume: up"),
    ("!volume:down", "Volume: diminuir", "Volume: down"),
    ("!volume:mute", "Volume: mudo", "Volume: mute"),
    ("!toggle", "Mostrar / esconder os widgets", "Show / hide the widgets"),
    ("!refresh", "Atualizar este widget", "Refresh this widget"),
    ("!reload", "Recarregar todos os widgets", "Reload all widgets"),
];

/// Friendly name of a preset value, if it is one.
pub fn preset_label(list: &'static [(&'static str, &'static str, &'static str)], v: &str) -> Option<&'static str> {
    list.iter().find(|(k, _, _)| *k == v).map(|(_, pt, en)| t(pt, en))
}

/// Friendly name of a text that is just one of [`INSERTS`]. `{time:%H:%M}` is
/// the older way to write `{time('%H:%M')}`.
pub fn insert_label(text: &str) -> Option<&'static str> {
    let old = text.strip_prefix("{time:").and_then(|s| s.strip_suffix('}'));
    match old {
        Some(f) => preset_label(INSERTS, &format!("{{time('{f}')}}")),
        None => preset_label(INSERTS, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPES: [&str; 9] = ["text", "rect", "bar", "graph", "ring", "image", "spectrum", "input", "calendar"];

    /// Every place and key the editor lists.
    fn all() -> Vec<(Ctx<'static>, &'static str)> {
        let list = |c: Ctx<'static>, keys: &[&'static str]| keys.iter().map(|k| (c, *k)).collect::<Vec<_>>();
        let mut v = [list(Ctx::Widget, WIDGET_KEYS), list(Ctx::Background, BACKGROUND_KEYS), list(Ctx::Web, WEB_KEYS)].concat();
        for t in TYPES {
            v.extend(list(Ctx::Element(t), type_keys(t)));
            v.extend(list(Ctx::Element(t), COMMON_KEYS));
        }
        v
    }

    #[test]
    fn every_key_has_a_name_in_both_languages() {
        let _lang = crate::i18n::test_lock();
        for lang in ["pt", "en"] {
            crate::i18n::set(lang);
            for (ctx, key) in all() {
                let f = info(ctx, key).unwrap_or_else(|| panic!("{ctx:?} {key} has no entry"));
                assert!(!f.label.is_empty(), "{ctx:?} {key}");
            }
        }
        assert!(info(Ctx::Widget, "nope").is_none() && info(Ctx::Element("rect"), "text").is_none());
    }

    /// A default the control cannot show would be written wrong to the file.
    #[test]
    fn defaults_fit_their_controls() {
        for (ctx, key) in all() {
            let kind = info(ctx, key).unwrap().kind;
            for v in [engine_default(ctx, key), Some(starter_value(key, kind))].into_iter().flatten() {
                let number = v.is_integer() || v.is_float();
                let ok = match kind {
                    Kind::Bool => v.is_bool(),
                    Kind::Int | Kind::Float | Kind::Opacity255 | Kind::Opacity1 | Kind::Millis => number,
                    Kind::Color => v.as_str().is_some_and(|s| crate::controls::parse_color(s).is_some()),
                    Kind::Choice(c) => c.iter().any(|(k, _, _)| Some(*k) == v.as_str()),
                    Kind::Data | Kind::Expr => number || v.is_str(),
                    Kind::Template | Kind::Action | Kind::File(_) | Kind::Font => v.is_str(),
                    Kind::Plain => true,
                };
                assert!(ok, "{ctx:?} {key}: {v} for {kind:?}");
            }
        }
    }

    /// The widgets we ship use only settings the editor shows with a name.
    #[test]
    fn shipped_widgets_are_fully_known() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut dirs = vec![root.join("widgets")];
        dirs.extend(std::fs::read_dir(root.join("gallery")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()));
        let mut n = 0;
        for p in dirs.iter().flat_map(|d| std::fs::read_dir(d).unwrap()).map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
            let doc: toml_edit::DocumentMut = std::fs::read_to_string(&p).unwrap().parse().unwrap();
            let check = |ctx: Ctx, t: &toml_edit::Table| {
                for (k, _) in t.iter().filter(|(_, i)| i.is_value()) {
                    assert!(k == "type" || info(ctx, k).is_some() || ["source", "max_width"].contains(&k), "{}: {ctx:?} {k}", p.display());
                }
            };
            check(Ctx::Widget, doc.as_table());
            if let Some(t) = doc.get("background").and_then(|i| i.as_table()) {
                check(Ctx::Background, t);
            }
            for t in doc.get("web").and_then(|i| i.as_array_of_tables()).into_iter().flatten() {
                check(Ctx::Web, t);
            }
            for t in doc.get("element").and_then(|i| i.as_array_of_tables()).into_iter().flatten() {
                check(Ctx::Element(t["type"].as_str().unwrap()), t);
            }
            n += 1;
        }
        assert!(n >= 16, "{n}");
    }

    #[test]
    fn presets_have_labels() {
        let _lang = crate::i18n::test_lock();
        crate::i18n::set("en");
        assert_eq!(preset_label(DATA, "cpu"), Some("CPU usage (%)"));
        crate::i18n::set("pt");
        assert_eq!(preset_label(DATA, "cpu"), Some("Uso da CPU (%)"));
        assert_eq!(preset_label(ACTIONS, "nope"), None);
        assert_eq!(insert_label("{time:%H:%M}"), insert_label("{time('%H:%M')}"));
        assert!(insert_label("{time:%H:%M}").is_some() && insert_label("{time:%H} h").is_none());
    }
}
