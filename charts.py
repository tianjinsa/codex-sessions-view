"""在 Qt 的逻辑像素坐标下绘制趋势和构成图，随窗口及屏幕缩放。"""

from __future__ import annotations

from decimal import Decimal
from math import floor

from PyQt6.QtCore import QPointF, QRectF, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QLinearGradient, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import QSizePolicy, QToolTip, QWidget

from ui_components import ACCENT, INK, MUTED

PART_COLORS = ("#9875F5", "#526BFA", "#15BFAB")
CENTER = Qt.AlignmentFlag.AlignCenter


def money(value: Decimal, symbol: str = "$", precision: int = 4) -> str:
    return f"{symbol}{value:,.{precision}f}"


def detailed_money(value: Decimal, symbol: str = "$") -> str:
    text = format(value, ".12f").rstrip("0").rstrip(".")
    return f"{symbol}{text or '0'}"


def compact(value: int | Decimal | float, digits: int = 1) -> str:
    for scale, suffix in ((10**12, "T"), (10**9, "B"), (10**6, "M"), (1000, "K")):
        if abs(value) >= scale:
            number = f"{value / scale:.{digits}f}"
            return (number.rstrip("0").rstrip(".") if digits else number) + suffix
    return f"{value:,}"


def chart_font(px: int, bold: bool = False) -> QFont:
    font = QFont("Segoe UI")
    font.setPixelSize(px)
    font.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
    return font


class SpendChart(QWidget):
    """展示最近 14 个活跃日，可切换指标。横坐标始终按日期升序。"""

    day_clicked = pyqtSignal(int)
    EMPTY = "所选范围内暂无费用记录"

    def __init__(self):
        super().__init__()
        self.values: list[tuple[str, Decimal | int]] = []
        self.symbol = "$"
        self.unit = ""
        self.empty_hint = self.EMPTY
        self.hovered = -1
        self.setMinimumHeight(160)
        self.setMouseTracking(True)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)

    def set_values(self, values, symbol: str, unit: str = "", *, empty_hint=EMPTY):
        self.empty_hint = empty_hint
        self.values = values[-14:]
        self.symbol, self.unit = symbol, unit
        self.hovered = -1
        self.setCursor(Qt.CursorShape.PointingHandCursor if values else Qt.CursorShape.ArrowCursor)
        self.setAccessibleDescription(self.empty_hint if not values else "，".join(
            f"{day} {self.exact(amount)}" for day, amount in self.values
        ))
        self.update()

    def exact(self, value):
        return f"{value:,} {self.unit}" if self.unit else detailed_money(value, self.symbol)

    def bar_label(self, value, width: float) -> str:
        """优先保留三位小数；窄列简写，不跨越相邻柱的边界。"""
        metrics = QFontMetrics(chart_font(11, True))
        if self.unit:
            choices = (f"{value:,}", compact(value), compact(value, 0))
        else:
            precisions = [n for n in (3, 2, 1, 0) if value == 0 or round(value, n)]
            choices = [money(value, self.symbol, n) for n in precisions]
            if value >= 1000:
                choices.extend(self.symbol + compact(value, n) for n in (1, 0))
                choices.extend(compact(value, n) for n in (1, 0))
            elif 0 < value < Decimal(".001"):
                choices = [f"<{self.symbol}0.001", "<.001"]
            else:
                choices.extend(f"{value:.{n}f}" for n in precisions)
                if 0 < value < Decimal("0.1"):
                    choices.append("<0.1")
        return next((s for s in choices if metrics.horizontalAdvance(s) <= width), "")

    def slot_width(self):
        return max(1, self.width() - 4) / max(1, len(self.values))

    def index_at(self, x: float):
        index = floor((x - 2) / self.slot_width())
        return index if 0 <= index < len(self.values) else -1

    def mouseMoveEvent(self, event):
        index = self.index_at(event.position().x())
        if index != self.hovered:
            self.hovered = index
            self.update()
            if index != -1:
                day, amount = self.values[index]
                QToolTip.showText(event.globalPosition().toPoint(), f"{day}    {self.exact(amount)}\n点击查看当日会话", self)
            else:
                QToolTip.hideText()

    def leaveEvent(self, event):
        self.hovered = -1
        QToolTip.hideText()
        self.update()

    def mouseReleaseEvent(self, event):
        index = self.index_at(event.position().x())
        if event.button() == Qt.MouseButton.LeftButton and index != -1 and self.rect().contains(event.pos()):
            self.day_clicked.emit(index)

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        if not self.values:
            p.setPen(QColor(MUTED))
            p.drawText(self.rect(), CENTER, self.empty_hint)
            return
        peak = max(v for _, v in self.values)
        bottom = self.height() - 29
        height = bottom - 24
        slot = self.slot_width()
        width = min(46, slot * .52)
        for i in range(5):
            y = bottom - i * height / 4
            pen = QPen(QColor("#E5EAF4"), 1)
            if i:
                pen.setDashPattern([4, 4])
            p.setPen(pen)
            p.drawLine(QPointF(2, y), QPointF(self.width() - 2, y))

        for i, (day, amount) in enumerate(self.values):
            x = 2 + slot * (i + .5)
            focused = i == self.hovered or (self.hovered == -1 and peak and amount == peak)
            h = max(2, height * float(amount / peak)) if peak and amount else 0
            top = bottom - h
            if h:
                gradient = QLinearGradient(0, top, 0, bottom)
                gradient.setColorAt(0, QColor("#374CE8" if focused else "#7387FC"))
                gradient.setColorAt(1, QColor("#687FFF" if focused else "#B5C5FF"))
                bar = QPainterPath()
                radius = min(5, h / 2)
                bar.addRoundedRect(QRectF(x - width / 2, top, width, h), radius, radius)
                bar.addRect(QRectF(x - width / 2, bottom - radius, width, radius))
                bar.setFillRule(Qt.FillRule.WindingFill)
                p.fillPath(bar, gradient)
            p.setFont(chart_font(11, True))
            p.setPen(QColor(ACCENT if focused else "#4D5973"))
            p.drawText(QRectF(x - slot / 2, top - 22, slot, 18), CENTER, self.bar_label(amount, slot - 2))
            p.setFont(chart_font(11))
            p.setPen(QColor(MUTED))
            if slot >= p.fontMetrics().horizontalAdvance(day) + 3 or i % 2 == (len(self.values) - 1) % 2:
                p.drawText(QRectF(x - slot / 2, bottom + 6, slot, 20), CENTER, day)


class RingChart(QWidget):
    """共用构成图。扇区宽度按真实比例计算，思考量不重复进入环图。"""

    def __init__(self):
        super().__init__()
        self.parts = []
        self.caption, self.value = "", "—"
        self.setMinimumSize(94, 104)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)

    def set_parts(self, parts, caption: str, value: str):
        self.parts = list(parts)
        self.caption, self.value = caption, value
        description = "\n".join(f"{name}    {amount}   {ratio:.1%}" for name, amount, ratio in self.parts)
        self.setToolTip(description)
        self.setAccessibleDescription(description)
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        size = min(self.width() - 2, self.height() - 2, 186)
        stroke = max(10, round(size * .126))
        rect = QRectF(0, 0, size - stroke, size - stroke)
        rect.moveCenter(QRectF(self.rect()).center())
        start = 90 * 16
        count = sum(ratio > 0 for _, _, ratio in self.parts)
        if not count:
            p.setPen(QPen(QColor("#E9EDF5"), stroke))
            p.drawArc(rect, start, 360 * 16)
        for color, (_, _, ratio) in zip(PART_COLORS, self.parts):
            arc = round(ratio * 360 * 16)
            gap = min(36, arc // 5) if count > 1 else 0
            p.setPen(QPen(QColor(color), stroke, Qt.PenStyle.SolidLine, Qt.PenCapStyle.FlatCap))
            p.drawArc(rect, start - gap // 2, gap - arc)
            start -= arc
        font = chart_font(min(21, int(size * .145)), True)
        while font.pixelSize() > 10 and QFontMetrics(font).horizontalAdvance(self.value) > size - 2 * stroke - 6:
            font.setPixelSize(font.pixelSize() - 1)
        p.setFont(font)
        p.setPen(QColor(INK))
        p.drawText(rect.translated(0, -9), CENTER, self.value)
        p.setFont(chart_font(11))
        p.setPen(QColor(MUTED))
        p.drawText(rect.translated(0, 12), CENTER, self.caption)

