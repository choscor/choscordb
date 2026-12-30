#include "screens/keyboard_walk.h"

#include <QAbstractButton>
#include <QAbstractItemView>
#include <QAbstractScrollArea>
#include <QAbstractSpinBox>
#include <QAccessible>
#include <QApplication>
#include <QButtonGroup>
#include <QComboBox>
#include <QDialog>
#include <QFocusFrame>
#include <QHash>
#include <QLabel>
#include <QLineEdit>
#include <QMainWindow>
#include <QPlainTextEdit>
#include <QPointer>
#include <QPushButton>
#include <QSet>
#include <QSplitter>
#include <QTabBar>
#include <QToolButton>
#include <QtTest>
#include <cstdlib>

namespace choscordb::test {
namespace {
constexpr int longestWalk = 400;

QString describe(const QWidget& widget) {
    const auto name = widget.objectName().isEmpty() ? QString("<unnamed>") : widget.objectName();
    QString path;
    for (const auto* parent = widget.parentWidget(); parent && path.count('/') < 3;
         parent = parent->parentWidget())
        if (!parent->objectName().isEmpty() && !parent->objectName().startsWith("qt_"))
            path.prepend(parent->objectName() + "/");
    return QString("%1 %2%3").arg(widget.metaObject()->className(), path, name);
}

bool partOfAnotherControl(const QWidget& widget, const QWidget& surface) {
    for (const auto* parent = widget.parentWidget(); parent && parent != &surface;
         parent = parent->parentWidget())
        if (qobject_cast<const QLineEdit*>(parent) || qobject_cast<const QComboBox*>(parent) ||
            qobject_cast<const QAbstractSpinBox*>(parent) || qobject_cast<const QTabBar*>(parent) ||
            qobject_cast<const QAbstractItemView*>(parent))
            return true;
    return false;
}

bool usable(const QWidget& widget, const QWidget& surface) {
    return widget.isVisibleTo(&surface) && widget.isEnabled() && !widget.size().isEmpty() &&
           widget.window() == surface.window();
}

QList<QWidget*> controls(const QWidget& surface) {
    QList<QWidget*> found;
    for (auto* widget : surface.findChildren<QWidget*>()) {
        if (!usable(*widget, surface) || partOfAnotherControl(*widget, surface) ||
            widget->focusProxy())
            continue;
        if (qobject_cast<QAbstractButton*>(widget) || widget->focusPolicy() & Qt::TabFocus)
            found << widget;
    }
    return found;
}

bool closesDialogLikeEscape(const QWidget& widget, const QWidget& surface) {
    return qobject_cast<const QDialog*>(&surface) && widget.focusPolicy() == Qt::ClickFocus;
}

bool focusRingIsCut(const QWidget& field) {
    if (!qobject_cast<const QLineEdit*>(&field))
        return false;
    const auto frames = field.window()->findChildren<QFocusFrame*>();
    return std::ranges::none_of(frames, [&field](const auto* frame) {
        return frame->widget() == &field && frame->visibleRegion().boundingRect() == frame->rect();
    });
}

bool shareRow(const QWidget& field, const QWidget& button, const QWidget& surface) {
    constexpr int centerTolerance = 3;
    const auto center = [&surface](const QWidget& widget) {
        return widget.mapTo(&surface, widget.rect().center()).y();
    };
    if (std::abs(center(field) - center(button)) > centerTolerance)
        return false;
    const auto* common = field.parentWidget();
    while (common && !common->isAncestorOf(&button))
        common = common->parentWidget();
    return common && !qobject_cast<const QMainWindow*>(common) &&
           !qobject_cast<const QSplitter*>(common);
}

bool hasOwnTabStop(const QWidget& widget) {
    const auto* button = qobject_cast<const QAbstractButton*>(&widget);
    if (!button || !button->group() || !button->group()->exclusive())
        return true;
    return button->isChecked() || !button->group()->checkedButton();
}
}

QStringList unnamedControls(const QWidget& surface) {
    QStringList problems;
    for (auto* widget : controls(surface)) {
        const auto* interface = QAccessible::queryAccessibleInterface(widget);
        if (!interface || interface->text(QAccessible::Name).trimmed().isEmpty())
            problems << describe(*widget) + " has no name for a screen reader";
    }
    return problems;
}

QStringList unevenRows(const QWidget& surface) {
    QStringList problems;
    const auto found = surface.findChildren<QWidget*>();
    const auto shown = [&surface](const QWidget& widget) {
        return widget.isVisibleTo(&surface) && !widget.size().isEmpty() &&
               widget.window() == surface.window() && !partOfAnotherControl(widget, surface);
    };
    for (const auto* field : found) {
        if (!shown(*field) ||
            !(qobject_cast<const QLineEdit*>(field) || qobject_cast<const QComboBox*>(field) ||
              qobject_cast<const QAbstractSpinBox*>(field)))
            continue;
        for (const auto* button : found)
            if (qobject_cast<const QPushButton*>(button) && shown(*button) &&
                shareRow(*field, *button, surface) && field->height() != button->height())
                problems << QString("%1 is %2 px high, but %3 in the same row is %4 px high")
                                .arg(describe(*field))
                                .arg(field->height())
                                .arg(describe(*button))
                                .arg(button->height());
    }
    return problems;
}

QStringList repeatedFailures(const QWidget& surface) {
    QHash<QString, int> places;
    for (const auto* widget : surface.findChildren<QWidget*>()) {
        if (!widget->isVisible())
            continue;
        QString text;
        if (const auto* label = qobject_cast<const QLabel*>(widget))
            text = label->text();
        else if (const auto* pane = qobject_cast<const QPlainTextEdit*>(widget))
            text = pane->toPlainText();
        auto lines = text.split('\n');
        lines.removeDuplicates();
        for (const auto& line : std::as_const(lines))
            if (line.contains("Could not") || line.contains("no such column"))
                ++places[line];
    }
    QStringList problems;
    for (auto place = places.cbegin(); place != places.cend(); ++place)
        if (place.value() > 1)
            problems
                << QString("A failure shows in %1 places: %2").arg(place.value()).arg(place.key());
    return problems;
}

bool comesToRest(QWidget& surface) {
    class LayoutCounter final : public QObject {
      public:
        int requests = 0;
        bool eventFilter(QObject*, QEvent* event) override {
            requests += event->type() == QEvent::LayoutRequest;
            return false;
        }
    } counter;
    surface.installEventFilter(&counter);
    for (int round = 0; round < 40; ++round) {
        if (round == 20)
            counter.requests = 0;
        QCoreApplication::sendPostedEvents();
        QCoreApplication::processEvents();
    }
    return counter.requests == 0;
}

QStringList keyboardProblems(QWidget& surface) {
    QStringList problems;
    const auto expected = controls(surface);
    auto* first = QApplication::focusWidget();
    if (!first || (first != &surface && !surface.isAncestorOf(first)))
        return {"The keyboard focus is outside the screen: " +
                (first ? describe(*first) : QString("no focus"))};
    QSet<QWidget*> visited;
    QList<QPointer<QWidget>> waiting{first};
    for (int step = 0; step < longestWalk && !waiting.isEmpty(); ++step) {
        const auto current = waiting.takeLast();
        if (!current || visited.contains(current))
            continue;
        visited.insert(current);
        if (!usable(*current, surface) && current != &surface)
            problems << describe(*current) + " has the focus but is not visible";
        bool leaves = false;
        for (const auto key : {Qt::Key_Tab, Qt::Key_Backtab, Qt::Key_F6}) {
            if (!current)
                break;
            current->setFocus();
            QTest::keyClick(current, key);
            auto* next = QApplication::focusWidget();
            if (!next || (next != &surface && !surface.isAncestorOf(next))) {
                problems << QKeySequence(key).toString() + " leaves the screen after " +
                                describe(*current);
                continue;
            }
            leaves = leaves || next != current;
            if (next != current && focusRingIsCut(*next))
                problems << describe(*next) + " does not show its full focus ring";
            waiting << next;
        }
        if (!leaves && current && expected.size() > 1)
            problems << "The keyboard cannot leave " + describe(*current);
    }
    for (auto* widget : expected)
        if (!visited.contains(widget) && hasOwnTabStop(*widget) &&
            !closesDialogLikeEscape(*widget, surface))
            problems << "The keyboard does not reach " + describe(*widget);
    return problems;
}
}
