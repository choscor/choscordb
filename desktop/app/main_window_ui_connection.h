#pragma once

class QComboBox;
class QFrame;
class QLabel;
class QMenu;
class QToolBar;
class QWidget;

namespace choscordb {
namespace design {
class StatusLine;
}

struct ConnectionToolbar {
    QComboBox* rowLimit;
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
