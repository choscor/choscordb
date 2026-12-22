#pragma once

class QFrame;
class QLabel;
class QMenu;
class QToolBar;
class QWidget;

namespace choscordb {
namespace design {
class Button;
class StatusLine;
}

struct ConnectionToolbar {
    design::Button* connection;
    QMenu* rowLimit;
    QMenu* queryOptions;
    QMenu* safetyLevel;
};

ConnectionToolbar buildConnectionToolbar(QToolBar* toolbar);

struct ResultFooterRow {
    QWidget* row;
    QLabel* connectionTag;
    QFrame* connectionToneLine;
};

ResultFooterRow buildResultFooterRow(design::StatusLine* footer);
}
