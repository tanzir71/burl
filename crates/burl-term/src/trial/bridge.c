// Test adapter for Ghostty's tagged values. The official header owns their layout.
#include <ghostty/vt.h>
#include <string.h>

#define CHECK(call) do { if ((call) != GHOSTTY_SUCCESS) return __LINE__; } while (0)

int vt_setup(GhosttyTerminal t, void *sender, GhosttyTerminalWritePtyFn reply) {
    if (strcmp(ghostty_version(), GHOSTTY_VT_VERSION)) return __LINE__;
    CHECK(ghostty_terminal_set(t, GHOSTTY_TERMINAL_OPT_USERDATA, sender));
    CHECK(ghostty_terminal_set(t, GHOSTTY_TERMINAL_OPT_WRITE_PTY, (const void*)reply));
    size_t lines = 10000, bytes = SIZE_MAX;
    CHECK(ghostty_terminal_set(t, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &bytes));
    CHECK(ghostty_terminal_set(t, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &lines));
    return 0;
}

int vt_scroll(GhosttyTerminal t, int delta, int bottom) {
    GhosttyTerminalScrollViewport op = {0};
    op.tag = bottom ? GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM : GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA;
    op.value.delta = -(int64_t)delta;
    CHECK(ghostty_terminal_scroll_viewport(t, op));
    return 0;
}

// Cursor x/y, visible, scrollback, viewport offset, alternate, input modes.
int vt_state(GhosttyTerminal t, uint32_t out[14]) {
    uint16_t x, y;
    bool visible;
    GhosttyTerminalScrollbar scroll;
    GhosttyTerminalScreen screen;
    CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_CURSOR_X, &x));
    CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_CURSOR_Y, &y));
    CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE, &visible));
    CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_SCROLLBAR, &scroll));
    CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen));
    out[0] = x;
    out[1] = y;
    out[2] = visible;
    out[3] = (uint32_t)(scroll.total - scroll.len);
    out[4] = out[3] - (uint32_t)scroll.offset;
    out[5] = screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE;
    GhosttyMode modes[8] = {
        GHOSTTY_MODE_CURSOR_KEYS, GHOSTTY_MODE_BRACKETED_PASTE, GHOSTTY_MODE_FOCUS_EVENT,
        GHOSTTY_MODE_MOUSE_EVENT_NORMAL, GHOSTTY_MODE_MOUSE_EVENT_BUTTON,
        GHOSTTY_MODE_MOUSE_EVENT_ANY, GHOSTTY_MODE_MOUSE_FORMAT_SGR, GHOSTTY_MODE_MOUSE_FORMAT_UTF8
    };
    for (int i = 0; i < 8; i++) {
        GhosttyTerminalModeConfig opt = { modes[i], false };
        CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_MODE, &opt));
        out[6+i] = opt.value;
    }
    return 0;
}

// Direct RGB and palette references use separate ranges.
static uint32_t color(GhosttyStyleColor c, uint32_t fallback) {
    if (c.tag == GHOSTTY_STYLE_COLOR_RGB) {
        GhosttyColorRgb rgb = c.value.rgb;
        return ((uint32_t)rgb.r << 16) | (rgb.g << 8) | rgb.b;
    }
    return (1u << 24) + (c.tag == GHOSTTY_STYLE_COLOR_PALETTE ? c.value.palette : fallback);
}

typedef struct {
    uint32_t width, wrap, fg, bg, underline, bold, strike, hidden;
    size_t count, len;
    uint32_t chars[32];
    uint8_t uri[512];
} Cell;

size_t vt_cell_size(void) { return sizeof(Cell); }

int vt_cell(GhosttyTerminal t, uint16_t x, uint32_t y, Cell *cell) {
    GhosttyPoint point = {0};
    point.tag = GHOSTTY_POINT_TAG_SCREEN;
    point.value.coordinate.x = x;
    point.value.coordinate.y = y;
    GhosttyGridRef ref;
    CHECK(ghostty_terminal_grid_ref(t, point, &ref));
    if (x == 0) {
        GhosttyRow row;
        bool wrap;
        CHECK(ghostty_grid_ref_row(&ref, &row));
        CHECK(ghostty_row_get(row, GHOSTTY_ROW_DATA_WRAP, &wrap));
        cell->wrap = wrap;
    }
    GhosttyCell c;
    GhosttyCellWide width;
    CHECK(ghostty_grid_ref_cell(&ref, &c));
    CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_WIDE, &width));
    cell->width = width == GHOSTTY_CELL_WIDE_WIDE ? 2 : width == GHOSTTY_CELL_WIDE_NARROW;
    if (!cell->width) return 0;
    GhosttyStyle style;
    CHECK(ghostty_grid_ref_style(&ref, &style));
    cell->bold = (style.flags & GHOSTTY_STYLE_FLAG_BOLD) != 0;
    cell->strike = (style.flags & GHOSTTY_STYLE_FLAG_STRIKETHROUGH) != 0;
    cell->hidden = (style.flags & GHOSTTY_STYLE_FLAG_INVISIBLE) != 0;
    cell->fg = color(style.fg_color, 256);
    cell->bg = color(style.bg_color, 257);
    if (style.flags & GHOSTTY_STYLE_FLAG_INVERSE) {
        uint32_t swap = cell->fg;
        cell->fg = cell->bg;
        cell->bg = swap;
    }
    cell->underline = GHOSTTY_STYLE_UNDERLINE(style) != GHOSTTY_SGR_UNDERLINE_NONE;
    CHECK(ghostty_grid_ref_graphemes(&ref, cell->chars, 32, &cell->count));
    CHECK(ghostty_grid_ref_hyperlink_uri(&ref, cell->uri, sizeof(cell->uri), &cell->len));
    return 0;
}
