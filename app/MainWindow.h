#ifndef MAINWINDOW_H
#define MAINWINDOW_H

/**
 * @file MainWindow.h
 * @brief Main application window managing file loading (`plotview_parse`), inline error
 *        reporting, RAII cleanup (`plotview_job_free`), and background chunked streaming
 *        (`plotview_send_to_file`) using standard named functions (zero C++ lambdas).
 */

#include <QByteArray>
#include <QFrame>
#include <QLabel>
#include <QMainWindow>
#include <QProgressBar>
#include <QPushButton>
#include <atomic>
#include <memory>
#include <thread>
#include "PlotCanvas.h"
#include "plotview_ffi.h"

class MainWindow : public QMainWindow {
    Q_OBJECT

public:
    explicit MainWindow(QWidget* parent = nullptr);
    ~MainWindow() override;

    /** Loads and parses an HPGL `.plt` file from disk via Rust's `plotview_parse`. */
    bool loadPltFile(const QString& filePath);

private slots:
    void onOpenFileClicked();
    void onSendClicked();
    void onCancelClicked();
    void onDismissErrorClicked();
    void onCanvasCursorMoved(double xMm, double yMm);

    /** GUI-thread slot updating the progress bar after each <=256-byte chunk. */
    Q_INVOKABLE void handleSendProgress(qulonglong sent, qulonglong total);

    /** GUI-thread slot resetting button states once `plotview_send_to_file` returns. */
    Q_INVOKABLE void handleSendFinished(int exitCode, const QString& errMsg);

private:
    void joinWorkerIfRunning();
    void showErrorBanner(const QString& message);

    /** Entry point executed on `m_workerThread` to call `plotview_send_to_file`. */
    void runSendWorker(const FfiPlotJob* jobPtr, QByteArray utf8Path);

    /** C-ABI callback invoked by Rust after every <=256-byte chunk. */
    static void onRustSendProgress(size_t sent, size_t total, void* userData);

    /** C-ABI callback polled by Rust before every <=256-byte chunk. */
    static bool onRustSendCancelCheck(void* userData);

    // RAII smart pointer wrapping Rust's heap-allocated `FfiPlotJob*` with `plotview_job_free`.
    using JobPtr = std::unique_ptr<FfiPlotJob, decltype(&plotview_job_free)>;
    JobPtr m_job{nullptr, &plotview_job_free};
    QString m_loadedFileStem{"job"};

    QFrame* m_errorBanner = nullptr;
    QLabel* m_errorLabel = nullptr;
    PlotCanvas* m_canvas = nullptr;

    QLabel* m_jobInfoLabel = nullptr;
    QLabel* m_cursorCoordLabel = nullptr;
    QProgressBar* m_progressBar = nullptr;
    QPushButton* m_sendButton = nullptr;
    QPushButton* m_cancelButton = nullptr;

    std::thread m_workerThread;
    std::atomic<bool> m_isSending{false};
    std::atomic<bool> m_cancelRequested{false};
};

#endif // MAINWINDOW_H
