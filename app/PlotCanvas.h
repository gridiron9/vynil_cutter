#ifndef PLOTCANVAS_H
#define PLOTCANVAS_H

/**
 * @file PlotCanvas.h
 * @brief Custom `QPainter` widget rendering HPGL cut paths and travel moves on a
 *        light paper-style (`#F8FAFC`) canvas with adaptive `1-2-5 x 10^n` millimeter
 *        grid lines, top/left millimeter rulers (`#E2E8F0`), start/end markers, and
 *        an offscreen HiDPI `QPixmap` cache for smooth 60+ FPS panning and zooming.
 */

#include <QPixmap>
#include <QPointF>
#include <QWidget>
#include "plotview_ffi.h"

class PlotCanvas : public QWidget {
    Q_OBJECT

public:
    explicit PlotCanvas(QWidget* parent = nullptr);

    /** Attaches a non-owning pointer to the active Rust `FfiPlotJob` and fits the view. */
    void setJob(const FfiPlotJob* job);

    /** Toggles rendering of dashed amber blade-up rapid travel segments. */
    void setShowTravelMoves(bool show);

    /** Resets zoom and pan so the entire job fits comfortably inside the paper viewport. */
    void zoomToFit();

signals:
    /** Emitted whenever the mouse moves over the paper area with physical `(x, y)` in mm. */
    void cursorMovedMm(double xMm, double yMm);

protected:
    void paintEvent(QPaintEvent* event) override;
    void resizeEvent(QResizeEvent* event) override;
    void wheelEvent(QWheelEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;

private:
    /** Marks the offscreen HiDPI pixmap dirty and schedules a widget repaint. */
    void invalidateCache();

    /** Rasterizes the light paper, adaptive grid, travel moves, and cut strokes into `m_cachePixmap`. */
    void rebuildCache();

    /** Draws the top and left millimeter rulers (`#E2E8F0`) and live cursor tick indicators. */
    void drawRulers(QPainter& painter, double gridStepMm) const;

    /** Computes a clean `1-2-5 x 10^n` millimeter grid interval for the current zoom scale. */
    double computeGridStepMm() const;

    QPointF mmToScreen(double xMm, double yMm) const;
    QPointF screenToMm(const QPointF& screenPos) const;
    QColor colorForPen(int32_t pen) const;

    static constexpr double kRulerThicknessPx = 26.0;

    const FfiPlotJob* m_job = nullptr;
    bool m_showTravelMoves = true;
    double m_scalePxPerMm = 4.0;
    QPointF m_panOffsetPx{60.0, 420.0};
    QPoint m_lastMousePos;
    QPointF m_cursorScreenPos{-1.0, -1.0};

    // Offscreen HiDPI backing buffer preventing redundant per-frame vector rasterization.
    QPixmap m_cachePixmap;
    bool m_cacheDirty = true;
};

#endif // PLOTCANVAS_H
