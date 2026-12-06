/**
 * @file PlotCanvas.cpp
 * @brief Light paper-style (`#F8FAFC`) HPGL canvas with adaptive `1-2-5 x 10^n` mm grid,
 *        dynamic millimeter rulers (`#E2E8F0`), dashed amber travel moves, and 60+ FPS
 *        offscreen HiDPI `QPixmap` caching (instant affine transform during active pan/zoom).
 */

#include "PlotCanvas.h"

#include <QFont>
#include <QMouseEvent>
#include <QPainter>
#include <QWheelEvent>
#include <algorithm>
#include <cmath>

PlotCanvas::PlotCanvas(QWidget* parent)
    : QWidget(parent) {
    setMinimumSize(520, 380);
    setMouseTracking(true);
    setAutoFillBackground(false);

    // Single-shot timer used to re-rasterize crisp vector paths once wheel-zoom stops.
    m_zoomSettleTimer.setSingleShot(true);
    m_zoomSettleTimer.setInterval(110);
    connect(&m_zoomSettleTimer, &QTimer::timeout, this, &PlotCanvas::onZoomSettleTimeout);
}

void PlotCanvas::invalidateCache() {
    m_cacheDirty = true;
    update();
}

void PlotCanvas::onZoomSettleTimeout() {
    invalidateCache();
}

void PlotCanvas::setJob(const FfiPlotJob* job) {
    m_job = job;
    zoomToFit();
}

void PlotCanvas::setShowTravelMoves(bool show) {
    if (m_showTravelMoves != show) {
        m_showTravelMoves = show;
        invalidateCache();
    }
}

void PlotCanvas::zoomToFit() {
    m_zoomSettleTimer.stop();
    const double plotLeft = kRulerThicknessPx;
    const double plotTop = kRulerThicknessPx;
    const double plotW = std::max(1.0, static_cast<double>(width()) - plotLeft);
    const double plotH = std::max(1.0, static_cast<double>(height()) - plotTop);

    if (!m_job) {
        m_scalePxPerMm = 4.0;
        m_panOffsetPx = QPointF(plotLeft + 40.0, plotTop + plotH - 40.0);
        invalidateCache();
        return;
    }

    // Fetch the job's millimeter bounding box across FFI.
    const PlotBoundingBoxMm bb = plotview_job_bounding_box(m_job);
    if (!bb.has_cuts || bb.width <= 0.0 || bb.height <= 0.0) {
        m_scalePxPerMm = 4.0;
        m_panOffsetPx = QPointF(plotLeft + plotW * 0.5, plotTop + plotH * 0.5);
        invalidateCache();
        return;
    }

    constexpr double kMarginPx = 44.0;
    const double availW = std::max(1.0, plotW - 2.0 * kMarginPx);
    const double availH = std::max(1.0, plotH - 2.0 * kMarginPx);

    m_scalePxPerMm = std::min(availW / bb.width, availH / bb.height);

    // Center the bounding box inside the paper region (inverting Y so +Y points upward).
    const double drawnW = bb.width * m_scalePxPerMm;
    const double drawnH = bb.height * m_scalePxPerMm;
    const double leftPx = plotLeft + (plotW - drawnW) * 0.5;
    const double bottomPx = plotTop + (plotH + drawnH) * 0.5;

    m_panOffsetPx = QPointF(
        leftPx - bb.min_x * m_scalePxPerMm,
        bottomPx + bb.min_y * m_scalePxPerMm
    );

    invalidateCache();
}

QPointF PlotCanvas::mmToScreen(double xMm, double yMm) const {
    return QPointF(
        m_panOffsetPx.x() + xMm * m_scalePxPerMm,
        m_panOffsetPx.y() - yMm * m_scalePxPerMm
    );
}

QPointF PlotCanvas::screenToMm(const QPointF& screenPos) const {
    const double safeScale = std::max(1e-6, m_scalePxPerMm);
    return QPointF(
        (screenPos.x() - m_panOffsetPx.x()) / safeScale,
        (m_panOffsetPx.y() - screenPos.y()) / safeScale
    );
}

double PlotCanvas::computeGridStepMm() const {
    // Target ~64 pixels between major millimeter grid lines, snapped to 1-2-5 x 10^n.
    constexpr double kTargetSpacingPx = 64.0;
    const double rawStepMm = kTargetSpacingPx / std::max(1e-6, m_scalePxPerMm);
    const double power10 = std::pow(10.0, std::floor(std::log10(rawStepMm)));
    const double normalized = rawStepMm / power10;

    if (normalized <= 1.0) {
        return 1.0 * power10;
    }
    if (normalized <= 2.0) {
        return 2.0 * power10;
    }
    if (normalized <= 5.0) {
        return 5.0 * power10;
    }
    return 10.0 * power10;
}

QColor PlotCanvas::colorForPen(int32_t pen) const {
    switch (pen) {
        case 1: return QColor("#1D4ED8"); // Deep Blueprint Blue
        case 2: return QColor("#DC2626"); // Crisp Crimson Red
        case 3: return QColor("#059669"); // Emerald Green
        case 4: return QColor("#7C3AED"); // Royal Violet
        default: return QColor("#0F766E");
    }
}

void PlotCanvas::rebuildCache() {
    const qreal dpr = devicePixelRatioF();
    const QSize physicalSize(
        std::max(1, static_cast<int>(std::ceil(width() * dpr))),
        std::max(1, static_cast<int>(std::ceil(height() * dpr)))
    );

    if (m_cachePixmap.size() != physicalSize || m_cachePixmap.devicePixelRatio() != dpr) {
        m_cachePixmap = QPixmap(physicalSize);
        m_cachePixmap.setDevicePixelRatio(dpr);
    }

    // Paint the light paper surface, adaptive grid, travel moves, and cut strokes
    // into the offscreen HiDPI QPixmap.
    QPainter painter(&m_cachePixmap);
    painter.setRenderHint(QPainter::Antialiasing, true);

    // 1. Light paper background (`#F8FAFC`).
    painter.fillRect(rect(), QColor("#F8FAFC"));

    // 2. Adaptive millimeter grid lines (`1-2-5 x 10^n` mm spacing).
    const double stepMm = computeGridStepMm();
    const QPointF topLeftMm = screenToMm(QPointF(kRulerThicknessPx, kRulerThicknessPx));
    const QPointF bottomRightMm = screenToMm(QPointF(width(), height()));

    const double minXMm = std::min(topLeftMm.x(), bottomRightMm.x());
    const double maxXMm = std::max(topLeftMm.x(), bottomRightMm.x());
    const double minYMm = std::min(topLeftMm.y(), bottomRightMm.y());
    const double maxYMm = std::max(topLeftMm.y(), bottomRightMm.y());

    painter.save();
    painter.setRenderHint(QPainter::Antialiasing, false);
    QPen minorGridPen(QColor("#E2E8F0"), 1.0);
    painter.setPen(minorGridPen);

    const double startX = std::floor(minXMm / stepMm) * stepMm;
    for (double x = startX; x <= maxXMm; x += stepMm) {
        const double sx = mmToScreen(x, 0.0).x();
        if (sx >= kRulerThicknessPx) {
            painter.drawLine(QPointF(sx, kRulerThicknessPx), QPointF(sx, height()));
        }
    }

    const double startY = std::floor(minYMm / stepMm) * stepMm;
    for (double y = startY; y <= maxYMm; y += stepMm) {
        const double sy = mmToScreen(0.0, y).y();
        if (sy >= kRulerThicknessPx) {
            painter.drawLine(QPointF(kRulerThicknessPx, sy), QPointF(width(), sy));
        }
    }

    // Highlight physical origin axes (X = 0 mm, Y = 0 mm) slightly stronger.
    QPen originPen(QColor("#94A3B8"), 1.2);
    painter.setPen(originPen);
    const QPointF originPx = mmToScreen(0.0, 0.0);
    if (originPx.x() >= kRulerThicknessPx && originPx.x() <= width()) {
        painter.drawLine(QPointF(originPx.x(), kRulerThicknessPx), QPointF(originPx.x(), height()));
    }
    if (originPx.y() >= kRulerThicknessPx && originPx.y() <= height()) {
        painter.drawLine(QPointF(kRulerThicknessPx, originPx.y()), QPointF(width(), originPx.y()));
    }
    painter.restore();

    if (!m_job) {
        painter.setPen(QColor("#475569"));
        QFont hintFont = painter.font();
        hintFont.setPointSize(11);
        painter.setFont(hintFont);
        painter.drawText(
            QRectF(kRulerThicknessPx, kRulerThicknessPx, width() - kRulerThicknessPx, height() - kRulerThicknessPx),
            Qt::AlignCenter,
            "Open an HPGL (.plt) file to preview cut paths"
        );
        m_cachedScalePxPerMm = m_scalePxPerMm;
        m_cachedPanOffsetPx = m_panOffsetPx;
        m_cacheDirty = false;
        return;
    }

    // 3. Draw blade-up rapid travel moves as dashed amber lines (`#D97706`).
    if (m_showTravelMoves) {
        const size_t travelCount = plotview_job_travel_count(m_job);
        const PlotSegmentMm* moves = plotview_job_travel_moves(m_job);
        if (moves != nullptr && travelCount > 0) {
            QPen travelPen(QColor("#D97706"), 1.1, Qt::DashLine);
            travelPen.setCosmetic(true);
            painter.setPen(travelPen);
            for (size_t i = 0; i < travelCount; ++i) {
                const PlotSegmentMm& seg = moves[i];
                painter.drawLine(
                    mmToScreen(seg.start.x, seg.start.y),
                    mmToScreen(seg.end.x, seg.end.y)
                );
            }
        }
    }

    // 4. Draw blade-down cut polylines zero-copy via `plotview_job_cut_path`.
    const size_t cutCount = plotview_job_cut_path_count(m_job);
    for (size_t i = 0; i < cutCount; ++i) {
        const PlotPolylineView poly = plotview_job_cut_path(m_job, i);
        if (poly.points == nullptr || poly.point_count < 2) {
            continue;
        }

        const QColor penColor = colorForPen(poly.pen);
        QPen cutPen(penColor, 1.8, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin);
        painter.setPen(cutPen);

        QPolygonF screenPoly;
        screenPoly.reserve(static_cast<int>(poly.point_count));
        for (size_t j = 0; j < poly.point_count; ++j) {
            const PlotPointMm& pt = poly.points[j];
            screenPoly.append(mmToScreen(pt.x, pt.y));
        }
        painter.drawPolyline(screenPoly);
    }

    m_cachedScalePxPerMm = m_scalePxPerMm;
    m_cachedPanOffsetPx = m_panOffsetPx;
    m_cacheDirty = false;
}

void PlotCanvas::drawRulers(QPainter& painter, double gridStepMm) const {
    painter.save();
    painter.setRenderHint(QPainter::Antialiasing, false);

    const QColor rulerBg("#E2E8F0");
    const QColor rulerBorder("#CBD5E1");
    const QColor rulerText("#334155");

    // Top horizontal ruler strip & left vertical ruler strip.
    painter.fillRect(QRectF(0.0, 0.0, width(), kRulerThicknessPx), rulerBg);
    painter.fillRect(QRectF(0.0, 0.0, kRulerThicknessPx, height()), rulerBg);

    painter.setPen(rulerBorder);
    painter.drawLine(QPointF(0.0, kRulerThicknessPx), QPointF(width(), kRulerThicknessPx));
    painter.drawLine(QPointF(kRulerThicknessPx, 0.0), QPointF(kRulerThicknessPx, height()));

    QFont rulerFont = painter.font();
    rulerFont.setPointSize(8);
    painter.setFont(rulerFont);
    painter.setPen(rulerText);

    const QPointF topLeftMm = screenToMm(QPointF(kRulerThicknessPx, kRulerThicknessPx));
    const QPointF bottomRightMm = screenToMm(QPointF(width(), height()));

    const double minXMm = std::min(topLeftMm.x(), bottomRightMm.x());
    const double maxXMm = std::max(topLeftMm.x(), bottomRightMm.x());
    const double minYMm = std::min(topLeftMm.y(), bottomRightMm.y());
    const double maxYMm = std::max(topLeftMm.y(), bottomRightMm.y());

    // Top ruler tick marks & mm labels.
    const double startX = std::floor(minXMm / gridStepMm) * gridStepMm;
    for (double x = startX; x <= maxXMm; x += gridStepMm) {
        const double sx = mmToScreen(x, 0.0).x();
        if (sx >= kRulerThicknessPx) {
            painter.drawLine(QPointF(sx, kRulerThicknessPx - 7.0), QPointF(sx, kRulerThicknessPx));
            painter.drawText(
                QRectF(sx + 3.0, 2.0, 56.0, kRulerThicknessPx - 6.0),
                Qt::AlignLeft | Qt::AlignVCenter,
                QString::number(x, 'g', 5)
            );
        }
    }

    // Left ruler tick marks & rotated mm labels.
    const double startY = std::floor(minYMm / gridStepMm) * gridStepMm;
    for (double y = startY; y <= maxYMm; y += gridStepMm) {
        const double sy = mmToScreen(0.0, y).y();
        if (sy >= kRulerThicknessPx) {
            painter.drawLine(QPointF(kRulerThicknessPx - 7.0, sy), QPointF(kRulerThicknessPx, sy));
            painter.save();
            painter.translate(12.0, sy - 3.0);
            painter.rotate(-90.0);
            painter.drawText(QRectF(0.0, -10.0, 56.0, 14.0), Qt::AlignLeft | Qt::AlignVCenter, QString::number(y, 'g', 5));
            painter.restore();
        }
    }

    // Top-left corner unit badge (`mm`).
    painter.fillRect(QRectF(0.0, 0.0, kRulerThicknessPx, kRulerThicknessPx), QColor("#CBD5E1"));
    painter.drawText(QRectF(0.0, 0.0, kRulerThicknessPx, kRulerThicknessPx), Qt::AlignCenter, "mm");

    // Live cursor position hairline ticks on both rulers.
    if (m_cursorScreenPos.x() >= kRulerThicknessPx && m_cursorScreenPos.y() >= kRulerThicknessPx) {
        painter.setPen(QPen(QColor("#2563EB"), 1.5));
        painter.drawLine(QPointF(m_cursorScreenPos.x(), 0.0), QPointF(m_cursorScreenPos.x(), kRulerThicknessPx));
        painter.drawLine(QPointF(0.0, m_cursorScreenPos.y()), QPointF(kRulerThicknessPx, m_cursorScreenPos.y()));
    }

    painter.restore();
}

void PlotCanvas::paintEvent(QPaintEvent* /*event*/) {
    // Only re-rasterize vectors when explicitly invalidated (job change, fit, resize,
    // visibility toggle, or after pan/zoom interaction settles).
    if (m_cacheDirty || m_cachePixmap.isNull()) {
        rebuildCache();
    }

    QPainter painter(this);

    // Fill background paper first so edges revealed during live drag-panning stay clean.
    painter.fillRect(rect(), QColor("#F8FAFC"));

    // Compute affine mapping from the cached pixmap's transform to the current transform.
    // During active pan/zoom, this blits the pre-rendered pixmap in < 1 ms (60+ FPS).
    const double safeCachedScale = std::max(1e-9, m_cachedScalePxPerMm);
    const double ratio = m_scalePxPerMm / safeCachedScale;
    const double dx = m_panOffsetPx.x() - ratio * m_cachedPanOffsetPx.x();
    const double dy = m_panOffsetPx.y() - ratio * m_cachedPanOffsetPx.y();

    painter.save();
    painter.translate(dx, dy);
    painter.scale(ratio, ratio);
    painter.setRenderHint(QPainter::SmoothPixmapTransform, std::abs(ratio - 1.0) > 1e-4);
    painter.drawPixmap(0, 0, m_cachePixmap);
    painter.restore();

    // Overlay the crisp top/left millimeter rulers and cursor ticks at 1:1 screen scale.
    drawRulers(painter, computeGridStepMm());
}

void PlotCanvas::resizeEvent(QResizeEvent* event) {
    QWidget::resizeEvent(event);
    zoomToFit();
}

void PlotCanvas::wheelEvent(QWheelEvent* event) {
    const double factor = (event->angleDelta().y() > 0) ? 1.15 : (1.0 / 1.15);
    const QPointF cursor = event->position();
    m_panOffsetPx = cursor + (m_panOffsetPx - cursor) * factor;
    m_scalePxPerMm *= factor;

    // Blit transformed cache immediately at 60+ FPS, then re-rasterize crisp vectors
    // 110 ms after wheel scrolling pauses.
    update();
    m_zoomSettleTimer.start();
}

void PlotCanvas::mousePressEvent(QMouseEvent* event) {
    if (event->button() == Qt::LeftButton) {
        m_lastMousePos = event->pos();
        m_isPanning = true;
    }
}

void PlotCanvas::mouseMoveEvent(QMouseEvent* event) {
    m_cursorScreenPos = event->position();
    const QPointF mmPos = screenToMm(m_cursorScreenPos);
    emit cursorMovedMm(mmPos.x(), mmPos.y());

    if (m_isPanning && (event->buttons() & Qt::LeftButton)) {
        const QPoint delta = event->pos() - m_lastMousePos;
        m_panOffsetPx += QPointF(delta.x(), delta.y());
        m_lastMousePos = event->pos();
    }

    // Repaint at 60+ FPS using the transformed cached pixmap; crisp vector rebuild runs on release.
    update();
}

void PlotCanvas::mouseReleaseEvent(QMouseEvent* event) {
    if (event->button() == Qt::LeftButton && m_isPanning) {
        m_isPanning = false;
        invalidateCache();
    }
}
