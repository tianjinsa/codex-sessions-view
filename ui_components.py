"""Qt 控件与本地图标。图标用 SVG 绘制，无需图标字体或网络资源。"""

from __future__ import annotations

from functools import lru_cache

from PyQt6.QtCore import QByteArray, QRectF, QSize, Qt
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QIcon, QPainter, QPainterPath, QPen, QPixmap
from PyQt6.QtSvg import QSvgRenderer
from PyQt6.QtWidgets import (
    QComboBox, QDateEdit, QFrame, QHBoxLayout, QLabel, QPushButton, QSizePolicy,
    QStyle, QStyledItemDelegate, QVBoxLayout,
)

ACCENT = "#465AED"
INK = "#192239"
MUTED = "#66748C"
PAGE = "#F5F7FB"

_PATHS = {
    "dot": "M12 12m-4 0a4 4 0 1 0 8 0a4 4 0 1 0-8 0",
    "dashboard": "M3 4h7v9H3z M14 4h7v5h-7z M3 17h7v4H3z M14 13h7v8h-7z",
    "chat": "M8 3h8a5 5 0 0 1 5 5v6a5 5 0 0 1-5 5H9l-5 3v-5a5 5 0 0 1-1-3V8a5 5 0 0 1 5-5z M8 9h8 M8 13h5",
    "cube": "M12 2l9 5v10l-9 5-9-5V7z M3 7l9 5 9-5 M12 12v10 M7.5 4.5l9 5",
    "calendar": "M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M7 3v4 M17 3v4 M3 10h18 M8 14h.1 M12 14h.1 M16 14h.1 M8 17h.1 M12 17h.1",
    "sliders": "M3 7h4m4 0h10M3 17h10m4 0h4 M7 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0 M13 17a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
    "help": "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0 M9 9a3 3 0 1 1 4 2.83q-1 .4-1 2.17 M12 17h.01",
    "refresh": "M20 11a8 8 0 0 0-14-4L3 10m0-6v6h6 M4 13a8 8 0 0 0 14 4l3-3m0 6v-6h-6",
    "export": "M12 3v12m-5-5 5 5 5-5 M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4",
    "folder": "M3 7V6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z M3 10h18",
    "file": "M5 4a2 2 0 0 1 2-2h7l5 5v13a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2z M13 2v6h6 M9 12h6 M9 16h5",
    "search": "M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0 M16 16l5 5",
    "down": "M6 9l6 6 6-6",
    "next": "M9 6l6 6-6 6",
    "arrow": "M4 12h16m-6-6 6 6-6 6",
    "wallet": "M20 8V6a2 2 0 0 0-2-2H6a3 3 0 0 0 0 6h15v10H6a3 3 0 0 1-3-3V7 M21 13h-4a2 2 0 0 0 0 4h4",
    "pulse": "M2 12h5l3-9 4 18 3-9h5",
    "layers": "M2 7l10-5 10 5-10 5z M2 12l10 5 10-5 M2 17l10 5 10-5",
    "gauge": "M3.5 18a10 10 0 1 1 17 0z M12 14l5-6 M12 14h.01",
    "bot": "M4 10a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3z M2 12v3 M22 12v3 M12 7V3H9 M9 12v2 M15 12v2",
    "sessions": "M3 4h14v12H3z M7 20h14V8 M7 9h6",
    "plus": "M5 12h14 M12 5v14",
    "reset": "M3 10a9 9 0 1 1 1 7 M3 4v6h6",
    "trash": "M3 6h18 M9 6V3h6v3 M6 6l1 15h10l1-15 M10 10v7 M14 10v7",
}
_LOGO = """
<path fill="#3145CA" d="M1 16l11-6 11 6-11 6z"/>
<path fill="#7D96FF" d="M1 11.6l11-6 11 6-11 6z"/>
<path fill="#465AED" d="M1 7.2l11-6 11 6-11 6z"/>
<path d="M9 5l4 2.2-4 2.2m5 0h3" fill="none" stroke="white" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>
"""


@lru_cache(maxsize=128)
def icon(name: str, color: str = MUTED, selected: str = "") -> QIcon:
    result = QIcon()
    for mode, tint in ((QIcon.Mode.Normal, color), (QIcon.Mode.Selected, selected)):
        if not tint:
            continue
        body = _LOGO if name == "logo" else (
            f'<path d="{_PATHS[name]}" stroke="{tint}" stroke-width="1.8" '
            'stroke-linecap="round" stroke-linejoin="round" fill="none"/>'
        )
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{body}</svg>'
        size = 128 if name == "logo" else 64
        pixmap = QPixmap(size, size)
        pixmap.fill(Qt.GlobalColor.transparent)
        painter = QPainter(pixmap)
        QSvgRenderer(QByteArray(svg.encode())).render(painter)
        painter.end()
        result.addPixmap(pixmap, mode)
    return result


def label(text: str, style: str) -> QLabel:
    widget = QLabel(text)
    widget.setTextFormat(Qt.TextFormat.PlainText)
    widget.setObjectName(style)
    return widget


def button(text: str, glyph: str, slot, style: str = "secondaryButton") -> QPushButton:
    widget = QPushButton(text)
    widget.setObjectName(style)
    color = {"primaryButton": "#FFFFFF", "textButton": ACCENT}.get(style, "#52617B")
    widget.setIcon(icon(glyph, color))
    widget.setIconSize(QSize(18, 18) if style == "sideButton" else QSize(16, 16))
    widget.setCursor(Qt.CursorShape.PointingHandCursor)
    widget.clicked.connect(slot)
    return widget


class FilterCombo(QComboBox):
    """统一绘制两端图标，避免平台主题隐藏下拉箭头。"""

    def __init__(self, glyph: str, width: int):
        super().__init__()
        self.glyph = glyph
        self.setFixedWidth(width)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setObjectName("filter")

    def paintEvent(self, event):
        super().paintEvent(event)
        painter = QPainter(self)
        color = ACCENT if self.currentIndex() > 0 else MUTED
        icon(self.glyph, color).paint(painter, 12, (self.height() - 16) // 2, 16, 16)
        icon("down").paint(painter, self.width() - 24, (self.height() - 14) // 2, 14, 14)


class CalendarEdit(QDateEdit):
    def paintEvent(self, event):
        super().paintEvent(event)
        painter = QPainter(self)
        icon("down").paint(painter, self.width() - 22, (self.height() - 14) // 2, 14, 14)


class Card(QFrame):
    def __init__(self):
        super().__init__()
        self.setObjectName("card")


class MetricCard(Card):
    def __init__(self, title: str, glyph: str, color: str, tint: str, *, primary=False):
        super().__init__()
        self.primary = primary
        if primary:
            self.setObjectName("primaryCard")
        layout = QVBoxLayout(self)
        layout.setContentsMargins(18, 13, 16, 14)
        layout.setSpacing(3)
        heading = QHBoxLayout()
        heading.setSpacing(8)
        badge = QLabel()
        badge.setFixedSize(26, 26)
        badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
        badge.setStyleSheet(f"background: {tint}; border-radius: 8px;")
        badge.setPixmap(icon(glyph, color).pixmap(QSize(16, 16), self.devicePixelRatioF()))
        heading.addWidget(badge)
        heading.addWidget(label(title, "metricTitle"), 1)
        layout.addLayout(heading)
        self.value = label("—", "metricValue")
        self.value.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
        self.caption = label("等待扫描", "caption")
        for widget in (self.value, self.caption):
            widget.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
            layout.addWidget(widget)
        self.setMinimumHeight(116)
        self.texts = ("—", "等待扫描")

    def set_metric(self, value: str, caption: str):
        self.texts = (value, caption)
        self.fit_text()

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self.fit_text()

    def fit_text(self):
        # 超长整数和自定义货币符号不可把相邻卡片挤出视口。
        width = self.width() - 38
        size = 29 if self.primary else 27
        for text, (widget, maximum, minimum) in zip(self.texts, ((self.value, size, 12), (self.caption, 12, 10))):
            font = widget.font()
            font.setPixelSize(maximum)
            while font.pixelSize() > minimum and QFontMetrics(font).horizontalAdvance(text) > width:
                font.setPixelSize(font.pixelSize() - 1)
            style = f"font-size: {font.pixelSize()}px;"
            if widget.styleSheet() != style:
                widget.setStyleSheet(style)
            widget.setText(QFontMetrics(font).elidedText(text, Qt.TextElideMode.ElideRight, max(1, width)))
            widget.setToolTip(text if font.pixelSize() == minimum else "")

    def paintEvent(self, event):
        super().paintEvent(event)
        if not self.primary:
            return
        # 等距曲线只铺在金额右侧，留出正文的对比度。
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        clip = QPainterPath()
        clip.addRoundedRect(QRectF(self.rect()), 14, 14)
        p.setClipPath(clip)
        p.setPen(QPen(QColor(255, 255, 255, 42), 1))
        w, h = self.width(), self.height()
        for i in range(15):
            curve = QPainterPath()
            curve.moveTo(w * .35, h + 6 + i * 3)
            curve.cubicTo(w * .74, h - 58 + i * 7, w * .83, h + 20, w + 12, 4 + i * 6)
            p.drawPath(curve)


class SessionDelegate(QStyledItemDelegate):
    """用两行显示标题及工作区，保留原单元格供排序、辅助工具与悬停使用。"""

    def paint(self, painter, option, index):
        session = index.data(Qt.ItemDataRole.UserRole)
        if session is None:
            return super().paint(painter, option, index)
        rect = option.rect
        painter.save()
        painter.setClipRect(rect)
        if option.state & QStyle.StateFlag.State_Selected:
            painter.fillRect(rect, QColor("#E9EEFF"))
        elif option.state & QStyle.StateFlag.State_MouseOver:
            painter.fillRect(rect, QColor("#F5F7FF"))
        painter.fillRect(rect.left(), rect.bottom(), rect.width(), 1, QColor("#EFF1F6"))
        box = QRectF(rect.x() + 12, rect.center().y() - 15, 30, 30)
        glyph, tint, color = ("bot", "#F2EDFF", "#8856DF") if session.is_subagent else ("chat", "#EAF0FF", ACCENT)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(tint))
        painter.drawRoundedRect(box, 8, 8)
        icon(glyph, color).paint(painter, box.adjusted(7, 7, -7, -7).toRect())
        text = rect.adjusted(52, 0, -8, 0)
        font = QFont(option.font)
        for title, offset, size, color in (
            (session.title, -10, 13, INK),
            (session.workspace if session.workspace != session.title else session.session_id, 9, 11, MUTED),
        ):
            font.setPixelSize(size)
            painter.setFont(font)
            painter.setPen(QColor(color))
            value = painter.fontMetrics().elidedText(title, Qt.TextElideMode.ElideRight, text.width())
            painter.drawText(text.translated(0, offset), Qt.AlignmentFlag.AlignVCenter, value)
        painter.restore()


class MeterDelegate(QStyledItemDelegate):
    """在数字左侧的剩余空间绘制占比。列太窄时优先完整显示数字。"""

    def __init__(self, table, color=ACCENT):
        super().__init__(table)
        self.color = QColor(color)
        self.maximum = 1

    def paint(self, painter, option, index):
        super().paint(painter, option, index)
        value = index.data(Qt.ItemDataRole.UserRole)
        if not value or not self.maximum:
            return
        rect = option.rect
        width = min(86, rect.width() - option.fontMetrics.horizontalAdvance(index.data()) - 36)
        if width < 25:
            return
        painter.save()
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        bar = QRectF(rect.left() + 11, rect.center().y() - 2, width, 5)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor("#E9EDF5"))
        painter.drawRoundedRect(bar, 2.5, 2.5)
        bar.setWidth(width * min(1, float(value / self.maximum)))
        painter.setBrush(self.color)
        painter.drawRoundedRect(bar, 2.5, 2.5)
        painter.restore()

