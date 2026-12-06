/**
 * @file main.cpp
 * @brief Application entry point for the `plotview` Qt 6 vinyl-cutter previewer.
 */

#include <QApplication>
#include "MainWindow.h"

int main(int argc, char* argv[]) {
    QApplication app(argc, argv);
    app.setApplicationName("plotview");
    app.setOrganizationName("PlotView");

    MainWindow window;
    window.resize(1120, 760);
    window.show();

    if (argc > 1) {
        window.loadPltFile(QString::fromLocal8Bit(argv[1]));
    }

    return app.exec();
}
