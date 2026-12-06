/**
 * @file MainWindow.cpp
 * @brief Implements file loading via `plotview_parse`, inline error banner feedback,
 *        live cursor coordinate display, and asynchronous chunked sending via
 *        `plotview_send_to_file` using plain named functions (zero lambdas).
 */

#include "MainWindow.h"

#include <QDir>
#include <QFile>
#include <QFileDialog>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QMetaObject>
#include <QToolBar>
#include <QVBoxLayout>

MainWindow::MainWindow(QWidget* parent)
    : QMainWindow(parent) {
    setWindowTitle("plotview — HPGL Vinyl Cutter Previewer & Simulator");

    auto* central = new QWidget(this);
    auto* layout = new QVBoxLayout(central);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);

    // 1. Inline dismissible error banner (shown for HPGL parse errors like `broken.plt`).
    m_errorBanner = new QFrame(central);
    m_errorBanner->setVisible(false);
    m_errorBanner->setStyleSheet(
        "QFrame { background-color: #FEE2E2; border-bottom: 1px solid #FCA5A5; }"
        "QLabel { color: #991B1B; font-weight: 600; }"
        "QPushButton { background-color: #FECACA; color: #7F1D1D; border: 1px solid #F87171; "
        "              border-radius: 4px; padding: 3px 10px; font-weight: 600; }"
        "QPushButton:hover { background-color: #FCA5A5; }"
    );
    auto* bannerLayout = new QHBoxLayout(m_errorBanner);
    bannerLayout->setContentsMargins(12, 8, 12, 8);
    m_errorLabel = new QLabel(m_errorBanner);
    m_errorLabel->setWordWrap(true);
    auto* dismissBtn = new QPushButton("Dismiss", m_errorBanner);
    bannerLayout->addWidget(m_errorLabel, 1);
    bannerLayout->addWidget(dismissBtn);
    layout->addWidget(m_errorBanner);

    // 2. Central light-paper HPGL canvas (`#F8FAFC`) with adaptive mm grid & rulers.
    m_canvas = new PlotCanvas(central);
    layout->addWidget(m_canvas, 1);

    // 3. Bottom status & transmission control bar (dark slate contrast with always-visible progress bar).
    auto* bottomBar = new QFrame(central);
    bottomBar->setStyleSheet(
        "QFrame { background-color: #1E293B; border-top: 1px solid #334155; }"
        "QLabel { color: #F1F5F9; font-size: 12px; }"
        "QProgressBar { background-color: #0F172A; color: #F8FAFC; border: 1px solid #475569; "
        "               border-radius: 4px; text-align: center; min-height: 22px; min-width: 220px; font-weight: 600; }"
        "QProgressBar::chunk { background-color: #2563EB; border-radius: 3px; }"
        "QPushButton { background-color: #2563EB; color: #FFFFFF; border: none; "
        "              border-radius: 4px; padding: 6px 14px; font-weight: 600; }"
        "QPushButton:hover { background-color: #1D4ED8; }"
        "QPushButton:disabled { background-color: #475569; color: #94A3B8; }"
    );

    auto* controlsBar = new QHBoxLayout(bottomBar);
    controlsBar->setContentsMargins(12, 8, 12, 8);
    controlsBar->setSpacing(12);

    m_jobInfoLabel = new QLabel("Ready — Open an HPGL (.plt) file", bottomBar);
    m_cursorCoordLabel = new QLabel("X: 0.0 mm  Y: 0.0 mm", bottomBar);
    m_cursorCoordLabel->setMinimumWidth(165);

    m_progressBar = new QProgressBar(bottomBar);
    m_progressBar->setRange(0, 100);
    m_progressBar->setValue(0);
    m_progressBar->setTextVisible(true);
    m_progressBar->setFormat("Stream: %p%");

    m_sendButton = new QPushButton("Send / Export Stream...", bottomBar);
    m_sendButton->setEnabled(false);

    m_cancelButton = new QPushButton("Cancel", bottomBar);
    m_cancelButton->setEnabled(false);
    m_cancelButton->setStyleSheet(
        "QPushButton { background-color: #DC2626; color: #FFFFFF; border: none; "
        "              border-radius: 4px; padding: 6px 12px; font-weight: 600; }"
        "QPushButton:hover { background-color: #B91C1C; }"
        "QPushButton:disabled { background-color: #475569; color: #94A3B8; }"
    );

    controlsBar->addWidget(m_jobInfoLabel, 1);
    controlsBar->addWidget(m_cursorCoordLabel);
    controlsBar->addWidget(m_progressBar);
    controlsBar->addWidget(m_sendButton);
    controlsBar->addWidget(m_cancelButton);
    layout->addWidget(bottomBar);

    setCentralWidget(central);

    // 4. Top toolbar styled to match the dark-slate chrome.
    auto* toolbar = addToolBar("Main");
    toolbar->setMovable(false);
    toolbar->setStyleSheet(
        "QToolBar { background-color: #1E293B; border-bottom: 1px solid #334155; spacing: 8px; padding: 4px 8px; }"
        "QToolButton { color: #F8FAFC; padding: 5px 10px; border-radius: 4px; font-weight: 500; }"
        "QToolButton:hover { background-color: #334155; }"
        "QToolButton:checked { background-color: #2563EB; color: #FFFFFF; }"
    );

    QAction* openAct = toolbar->addAction("Open .plt");
    QAction* fitAct = toolbar->addAction("Zoom Fit");
    QAction* travelAct = toolbar->addAction("Show Travel Moves");
    travelAct->setCheckable(true);
    travelAct->setChecked(true);

    connect(openAct, &QAction::triggered, this, &MainWindow::onOpenFileClicked);
    connect(fitAct, &QAction::triggered, m_canvas, &PlotCanvas::zoomToFit);
    connect(travelAct, &QAction::toggled, m_canvas, &PlotCanvas::setShowTravelMoves);
    connect(m_sendButton, &QPushButton::clicked, this, &MainWindow::onSendClicked);
    connect(m_cancelButton, &QPushButton::clicked, this, &MainWindow::onCancelClicked);
    connect(dismissBtn, &QPushButton::clicked, this, &MainWindow::onDismissErrorClicked);
    connect(m_canvas, &PlotCanvas::cursorMovedMm, this, &MainWindow::onCanvasCursorMoved);
}

MainWindow::~MainWindow() {
    m_cancelRequested.store(true);
    joinWorkerIfRunning();
    // `m_job` automatically calls `plotview_job_free` after the worker thread joins.
}

void MainWindow::joinWorkerIfRunning() {
    if (m_workerThread.joinable()) {
        m_workerThread.join();
    }
}

void MainWindow::showErrorBanner(const QString& message) {
    m_errorLabel->setText(message);
    m_errorBanner->setVisible(true);
}

void MainWindow::onDismissErrorClicked() {
    m_errorBanner->setVisible(false);
}

void MainWindow::onCanvasCursorMoved(double xMm, double yMm) {
    m_cursorCoordLabel->setText(
        QString("X: %1 mm  Y: %2 mm")
            .arg(xMm, 0, 'f', 1)
            .arg(yMm, 0, 'f', 1)
    );
}

bool MainWindow::loadPltFile(const QString& filePath) {
    if (m_isSending.load()) {
        showErrorBanner("Cannot load a new file while transmission is active.");
        return false;
    }

    QFile file(filePath);
    if (!file.open(QIODevice::ReadOnly)) {
        showErrorBanner("Could not open file: " + filePath);
        return false;
    }

    // 1. Read the entire `.plt` file into a contiguous `QByteArray` in C++ RAM.
    const QByteArray rawBytes = file.readAll();

    // 2. Pass the raw pointer and byte length across FFI into Rust's `plotview_parse`.
    const PlotParseResult parsed = plotview_parse(
        reinterpret_cast<const uint8_t*>(rawBytes.constData()),
        static_cast<size_t>(rawBytes.size())
    );

    if (parsed.job == nullptr) {
        showErrorBanner(
            QString("HPGL Parse Error in %1 at byte %2: %3")
                .arg(QFileInfo(filePath).fileName())
                .arg(parsed.error_offset)
                .arg(QString::fromUtf8(parsed.error_message))
        );
        return false;
    }

    // 3. Hide any previous error banner and replace the active job via RAII.
    const QFileInfo info(filePath);
    m_loadedFileStem = info.completeBaseName();
    m_errorBanner->setVisible(false);
    m_job.reset(parsed.job);
    m_canvas->setJob(m_job.get());
    m_sendButton->setEnabled(true);
    m_progressBar->setValue(0);
    m_progressBar->setFormat("Stream: 0%");

    const PlotBoundingBoxMm bb = plotview_job_bounding_box(m_job.get());
    m_jobInfoLabel->setText(
        QString("%1  |  Cuts: %2  |  Travels: %3  |  Size: %4 x %5 mm")
            .arg(info.fileName())
            .arg(plotview_job_cut_path_count(m_job.get()))
            .arg(plotview_job_travel_count(m_job.get()))
            .arg(bb.width, 0, 'f', 1)
            .arg(bb.height, 0, 'f', 1)
    );

    return true;
}

void MainWindow::onOpenFileClicked() {
    const QString path = QFileDialog::getOpenFileName(
        this,
        "Open HPGL Plot File",
        QString(),
        "HPGL Plot Files (*.plt *.hpgl);;All Files (*)"
    );
    if (!path.isEmpty()) {
        loadPltFile(path);
    }
}

void MainWindow::onSendClicked() {
    if (!m_job || m_isSending.load()) {
        return;
    }

    // Default to `<stem>_out.plt` in the current working directory so source files in
    // `samples/` are never accidentally overwritten during testing.
    const QString suggestedName = QDir::current().filePath(m_loadedFileStem + "_out.plt");
    const QString outPath = QFileDialog::getSaveFileName(
        this,
        "Select Output File or Serial Device Path",
        suggestedName,
        "HPGL Files (*.plt);;All Files (*)"
    );
    if (outPath.isEmpty()) {
        return;
    }

    joinWorkerIfRunning();
    m_errorBanner->setVisible(false);
    m_isSending.store(true);
    m_cancelRequested.store(false);
    m_sendButton->setEnabled(false);
    m_cancelButton->setEnabled(true);
    m_progressBar->setValue(0);
    m_progressBar->setFormat("Stream: 0%");
    m_jobInfoLabel->setText("Streaming atomic HPGL chunks...");

    // Start `MainWindow::runSendWorker` directly on `std::thread` (no lambda wrapper).
    m_workerThread = std::thread(
        &MainWindow::runSendWorker,
        this,
        m_job.get(),
        outPath.toUtf8()
    );
}

void MainWindow::runSendWorker(const FfiPlotJob* jobPtr, QByteArray utf8Path) {
    char errBuf[256] = {0};
    constexpr uint32_t kChunkDelayMs = 15;

    // Pass named static functions `&MainWindow::onRustSendProgress` and
    // `&MainWindow::onRustSendCancelCheck` across the C ABI boundary.
    const int32_t exitCode = plotview_send_to_file(
        jobPtr,
        utf8Path.constData(),
        kChunkDelayMs,
        &MainWindow::onRustSendProgress,
        &MainWindow::onRustSendCancelCheck,
        this,
        errBuf,
        sizeof(errBuf)
    );

    const QString errMsg = QString::fromUtf8(errBuf);

    // Marshal completion back onto the Qt GUI thread via named slot `handleSendFinished`.
    QMetaObject::invokeMethod(
        this,
        "handleSendFinished",
        Qt::QueuedConnection,
        Q_ARG(int, static_cast<int>(exitCode)),
        Q_ARG(QString, errMsg)
    );
}

void MainWindow::onRustSendProgress(size_t sent, size_t total, void* userData) {
    auto* self = static_cast<MainWindow*>(userData);

    // Marshal chunk progress onto the Qt GUI thread via named slot `handleSendProgress`.
    QMetaObject::invokeMethod(
        self,
        "handleSendProgress",
        Qt::QueuedConnection,
        Q_ARG(qulonglong, static_cast<qulonglong>(sent)),
        Q_ARG(qulonglong, static_cast<qulonglong>(total))
    );
}

bool MainWindow::onRustSendCancelCheck(void* userData) {
    auto* self = static_cast<MainWindow*>(userData);
    return self->m_cancelRequested.load();
}

void MainWindow::handleSendProgress(qulonglong sent, qulonglong total) {
    const int pct = (total > 0) ? static_cast<int>((sent * 100) / total) : 100;
    m_progressBar->setValue(pct);
    m_progressBar->setFormat(QString("Stream: %1% (%2/%3 B)").arg(pct).arg(sent).arg(total));
}

void MainWindow::handleSendFinished(int exitCode, const QString& errMsg) {
    m_isSending.store(false);
    m_sendButton->setEnabled(true);
    m_cancelButton->setEnabled(false);

    if (exitCode == 0) {
        m_progressBar->setValue(100);
        m_progressBar->setFormat("Stream: 100% (Done)");
        m_jobInfoLabel->setText("Transmission completed.");
    } else if (exitCode == 1) {
        m_progressBar->setFormat("Stream: Cancelled");
        m_jobInfoLabel->setText("Transmission cancelled (pen lifted).");
    } else {
        m_progressBar->setFormat("Stream: Error");
        m_jobInfoLabel->setText("Transmission failed.");
        showErrorBanner("Send Error: " + errMsg);
    }
}

void MainWindow::onCancelClicked() {
    if (m_isSending.load()) {
        m_cancelRequested.store(true);
        m_cancelButton->setEnabled(false);
        m_jobInfoLabel->setText("Cancelling after current chunk...");
    }
}
