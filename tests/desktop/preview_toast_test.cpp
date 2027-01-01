#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "dialog_sections_checks.h"
#include "preview_test.h"
#include "tools/preview/preview_window.h"

#include <QAbstractButton>
#include <QApplication>
#include <QDialog>
#include <QEnterEvent>
#include <QEvent>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QSpinBox>
#include <QTimer>
#include <QToolButton>
#include <QVBoxLayout>
#include <QWidget>
#include <QtTest>
#include <functional>

void PreviewTest::toastCardUsesTokenInsetsWidthAndSharedDismissButton() {
    using namespace choscordb::design;
    QWidget host;
    host.resize(800, 480);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Connection test succeeded.", "Example Postgres answered.",
                    choscordb::ToastVariant::Success, 0);
    QTRY_VERIFY(toast.isVisible());
    QCOMPARE(toast.width(), dimension(Dimension::ToastWidth));
    auto* dismiss = toast.findChild<Button*>("toastDismiss");
    QVERIFY(dismiss);
    QCOMPARE(dismiss->variant(), ButtonVariant::Ghost);
    QCOMPARE(dismiss->buttonSize(), ButtonSize::IconSmall);
    QCOMPARE(dismiss->accessibleName(), QString("Dismiss notification"));
    QCOMPARE(dismiss->toolTip(), QString("Dismiss notification"));
    auto* icon = toast.findChild<QLabel*>("toastIcon");
    QVERIFY(icon);
    const int inset = spacing(Spacing::Four);
    QCOMPARE(icon->geometry().left(), inset);
    QCOMPARE(icon->geometry().top(), inset + spacing(Spacing::Half));
    QCOMPARE(dismiss->geometry().top(), spacing(Spacing::Two));
    QCOMPARE(toast.width() - 1 - dismiss->geometry().right(), spacing(Spacing::Two));
    QVERIFY(toast.contentsRect().top() >= inset);
    QCOMPARE(toast.alignment(), Qt::AlignLeft | Qt::AlignTop);
    QVERIFY(toast.height() - toast.contentsRect().bottom() - 1 >= inset);
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QTRY_VERIFY(toast.isHidden());
}

void PreviewTest::aShownToastTakesTheColorsOfANewTheme() {
    using namespace choscordb::design;
    QWidget host;
    host.resize(800, 480);
    ThemeManager theme;
    theme.setMode(ThemeMode::Light);
    theme.applyTo(host);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Could not save", "The disk is full.", choscordb::ToastVariant::Danger, 0);
    const auto light = resolvedThemeForWidget(toast).colors;
    QVERIFY(toast.text().contains(light.textDanger.name()));
    theme.setMode(ThemeMode::Dark);
    theme.applyTo(host);
    QCoreApplication::processEvents();
    const auto dark = resolvedThemeForWidget(toast).colors;
    QVERIFY(dark.textDefault != light.textDefault);
    QVERIFY(toast.text().contains(dark.textDanger.name()));
    QVERIFY(toast.text().contains(composite(withOpacity(dark.textDefault, 0.7), dark.base).name()));
}

void PreviewTest::toastActionRunsOnceAndClosesTheNotice() {
    using choscordb::ToastVariant;
    using namespace choscordb::design;
    QWidget host;
    host.resize(800, 480);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    int runs = 0;
    toast.showToast("Import complete", "Imported 2 connections.", ToastVariant::Success,
                    {"Undo", [&runs] { ++runs; }});
    toast.showToast("Saved", "The file was saved.", ToastVariant::Success, 0);
    auto* action = toast.findChild<Button*>("toastAction");
    QTRY_VERIFY(action->isVisible());
    QCOMPARE(action->text(), QString("Undo"));
    QVERIFY(action->geometry().top() > toast.contentsRect().bottom());
    QCOMPARE(toast.indent(), 0);
    QCOMPARE(action->geometry().left(), toast.contentsRect().left());
    QCOMPARE(toast.height() - 1 - action->geometry().bottom(), spacing(Spacing::Four));
    action->click();
    QCOMPARE(runs, 1);
    QTRY_VERIFY(toast.accessibleDescription().contains("The file was saved."));
    QVERIFY(action->isHidden());
}

void PreviewTest::longToastKeepsUndoAndDetailsApart() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Folder deleted", QString("A long sample sentence. ").repeated(60),
                    choscordb::ToastVariant::Success, {"Undo", [] {}});
    const auto* undo = toast.findChild<choscordb::design::Button*>("toastAction");
    const auto* details = toast.findChild<choscordb::design::Button*>("toastDetails");
    QTRY_VERIFY(undo->isVisible() && details->isVisible());
    QCOMPARE(details->geometry().left(), toast.contentsRect().left());
    QVERIFY(details->geometry().top() > toast.contentsRect().bottom());
    QVERIFY(details->geometry().bottom() < undo->geometry().top());
    QVERIFY(toast.rect().contains(undo->geometry()));
}

void PreviewTest::toastActionSpecimenShowsInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("feedback"));
    window.show();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        host->findChild<QPushButton*>("previewToast_action")->click();
        auto* toast = host->findChild<choscordb::ToastRegion*>("toastRegion");
        QTRY_VERIFY(toast->isVisible());
        auto* action = toast->findChild<QPushButton*>("toastAction");
        QVERIFY(action->isVisible());
        action->click();
        QTRY_VERIFY(toast->isHidden());
    }
}

void PreviewTest::replacingToastShowsLatestNoticeAndCountWithoutQueueing() {
    using choscordb::ToastVariant;
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showReplacingToast("Warning", "First background failure.", ToastVariant::Warning);
    QTRY_VERIFY(toast.isVisible());
    QVERIFY(toast.accessibleDescription().contains("First background failure."));
    toast.showReplacingToast("Error", "Second background failure.", ToastVariant::Danger);
    QVERIFY(toast.accessibleDescription().contains("Second background failure."));
    QVERIFY(!toast.accessibleDescription().contains("First background failure."));
    QVERIFY(toast.accessibleDescription().contains("2 notices"));
    QCOMPARE(toast.property("variant").toString(), QString("danger"));
    toast.clearReplacingToast("First background failure.");
    QVERIFY(toast.isVisible());
    QVERIFY(toast.accessibleDescription().contains("Second background failure."));
    QVERIFY(!toast.accessibleDescription().contains("notices"));
    toast.showReplacingToast("Warning", "Third background failure.", ToastVariant::Warning);
    toast.clearReplacingToast("Third background failure.");
    QVERIFY(toast.accessibleDescription().contains("Second background failure."));
    toast.clearReplacingToast("Second background failure.");
    QTRY_VERIFY(toast.isHidden());
    toast.showToast("Saved", "The file was saved.", ToastVariant::Success, 0);
    toast.showReplacingToast("Warning", "Queued one.", ToastVariant::Warning);
    toast.showReplacingToast("Warning", "Queued two.", ToastVariant::Warning);
    QVERIFY(toast.accessibleDescription().contains("The file was saved."));
    QTest::mouseClick(toast.findChild<QAbstractButton*>("toastDismiss"), Qt::LeftButton);
    QTRY_VERIFY(toast.accessibleDescription().contains("Queued two."));
    QVERIFY(toast.accessibleDescription().contains("2 notices"));
    toast.showToast("Exported", "The export finished.", ToastVariant::Success, 0);
    QVERIFY(toast.accessibleDescription().contains("The export finished."));
    QTest::mouseClick(toast.findChild<QAbstractButton*>("toastDismiss"), Qt::LeftButton);
    QTRY_VERIFY(toast.accessibleDescription().contains("Queued two."));
    QTest::mouseClick(toast.findChild<QAbstractButton*>("toastDismiss"), Qt::LeftButton);
    QTRY_VERIFY(toast.isHidden());
    toast.showReplacingToast("Warning", "Fresh notice.", ToastVariant::Warning);
    QTRY_VERIFY(toast.isVisible());
    QVERIFY(!toast.accessibleDescription().contains("notices"));
}

void PreviewTest::dismissedErrorRevealsTheEarlierErrorAndCoversSuccess() {
    using choscordb::ToastVariant;
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    auto* dismiss = toast.findChild<QAbstractButton*>("toastDismiss");
    toast.showToast("Saved", "The file was saved.", ToastVariant::Success, 0);
    toast.showReplacingToast("Error", "First failure.", ToastVariant::Danger);
    QVERIFY(toast.accessibleDescription().contains("First failure."));
    toast.showReplacingToast("Warning", "Passing notice.", ToastVariant::Warning);
    toast.showReplacingToast("Error", "Second failure.", ToastVariant::Danger);
    QVERIFY(toast.accessibleDescription().contains("3 notices"));
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QVERIFY(toast.accessibleDescription().contains("First failure."));
    QVERIFY(!toast.accessibleDescription().contains("notices"));
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QTRY_VERIFY(toast.isHidden());
}

void PreviewTest::dismissedToastStaysEmptyWhenTheHostResizes() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showReplacingToast("Warning", "Background failure.", choscordb::ToastVariant::Warning);
    QTRY_VERIFY(toast.isVisible());
    toast.findChild<QPushButton*>("toastDismiss")->click();
    QTRY_VERIFY(toast.isHidden());
    QCOMPARE(toast.text(), QString());
    host.resize(640, 400);
    QTRY_COMPARE(host.size(), QSize(640, 400));
    QCOMPARE(toast.text(), QString());
}

void PreviewTest::pinnedToastKeepsPriorityAndRestoresLatestNotice() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Saved", "Earlier notice", choscordb::ToastVariant::Success, 0);
    toast.showPinnedToast("Could not restore workspace", "invalid command input",
                          choscordb::ToastVariant::Danger);
    QCOMPARE(toast.property("variant").toString(), QString("danger"));
    QVERIFY(toast.accessibleDescription().contains("invalid command input"));
    toast.showToast("Background warning", "First pending notice", choscordb::ToastVariant::Warning,
                    0);
    QVERIFY(toast.text().contains("Could not restore workspace"));
    toast.showProgress("Loading", "Latest pending notice");
    QVERIFY(toast.text().contains("Could not restore workspace"));
    toast.clearNotice();
    QVERIFY(toast.text().contains("Could not restore workspace"));
    toast.showToast("Synced", "Latest pending notice", choscordb::ToastVariant::Success, 0);
    toast.clearPinnedToast();
    QVERIFY(toast.text().contains("Earlier notice"));
    auto* dismiss = toast.findChild<QAbstractButton*>("toastDismiss");
    QVERIFY(dismiss);
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QVERIFY(toast.text().contains("First pending notice"));
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QCOMPARE(toast.property("variant").toString(), QString("progress"));
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QCOMPARE(toast.property("variant").toString(), QString("success"));
    QVERIFY(toast.text().contains("Latest pending notice"));
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QTRY_VERIFY(toast.isHidden());
    toast.showToast("Saved", "Timed notice", choscordb::ToastVariant::Success, 100);
    toast.showPinnedToast("Could not restore workspace", "try again",
                          choscordb::ToastVariant::Danger);
    toast.clearPinnedToast();
    QVERIFY(toast.text().contains("Timed notice"));
    auto* timer = toast.findChild<QTimer*>();
    QVERIFY(timer->interval() >= 10000);
    QVERIFY(QMetaObject::invokeMethod(timer, "timeout", Qt::DirectConnection));
    QTRY_VERIFY(toast.isHidden());
}

void PreviewTest::dismissingPinnedToastPreservesLaterOrdinaryNotice() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showPinnedToast("Could not save workspace", "permission denied",
                          choscordb::ToastVariant::Danger);
    toast.showToast("Saved query", "Query export complete", choscordb::ToastVariant::Success, 0);
    auto* dismiss = toast.findChild<QAbstractButton*>("toastDismiss");
    QVERIFY(dismiss);
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QTRY_VERIFY(toast.isVisible() && toast.text().contains("Query export complete"));
    toast.clearPinnedToast();
    QVERIFY(toast.isVisible());
    QVERIFY(toast.accessibleDescription().contains("Query export complete"));
    toast.showPinnedToast("Could not close workspace", "disk full",
                          choscordb::ToastVariant::Danger);
    QVERIFY(toast.accessibleDescription().contains("disk full"));
}

void PreviewTest::pinnedToastSpecimenIsPresentInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("feedback"));
    window.show();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        auto* toast = host->findChild<choscordb::ToastRegion*>("toastRegion");
        auto* showPin = host->findChild<QPushButton*>("previewToast_pinned");
        auto* resolvePin = host->findChild<QPushButton*>("previewToast_resolvePinned");
        QVERIFY(toast && showPin && resolvePin);
        showPin->click();
        QTRY_VERIFY(toast->isVisible());
        QCOMPARE(toast->property("variant").toString(), QString("danger"));
        QVERIFY(toast->text().contains("Workspace recovery failed"));
        QVERIFY(toast->text().contains("invalid command input"));
        QVERIFY(!toast->findChild<QTimer*>()->isActive());
        toast->showToast("Saved", "Queued while recovery is unresolved",
                         choscordb::ToastVariant::Success, 0);
        QVERIFY(toast->text().contains("Workspace recovery failed"));
        resolvePin->click();
        QVERIFY(toast->text().contains("Queued while recovery is unresolved"));
        toast->clearNotice();
        auto* replacing = host->findChild<QPushButton*>("previewToast_replacing");
        QVERIFY(replacing);
        replacing->click();
        replacing->click();
        QTRY_VERIFY(toast->isVisible());
        QVERIFY(toast->text().contains("Pin rebind failed"));
        QVERIFY(toast->text().contains("2 notices"));
        toast->clearNotice();
        QVERIFY(toast->text().contains("Pin rebind failed"));
        QVERIFY(!toast->text().contains("notices"));
        toast->clearNotice();
        QTRY_VERIFY(toast->isHidden());
    }
}

void PreviewTest::aFailureStaysUntilItIsDismissedAndKeepsLaterNotices() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    auto* timer = toast.findChild<QTimer*>();
    QVERIFY(timer);
    toast.showToast("Error", "First notice", choscordb::ToastVariant::Danger);
    toast.showToast("Saved", "Second notice", choscordb::ToastVariant::Success, 100);
    toast.showToast("Error", "Third notice", choscordb::ToastVariant::Danger);
    QVERIFY(toast.text().contains("First notice"));
    QVERIFY(!timer->isActive());
    auto* dismiss = toast.findChild<QAbstractButton*>("toastDismiss");
    QVERIFY(dismiss);
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QVERIFY(toast.text().contains("Second notice"));
    QVERIFY(timer->interval() >= 10000);
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QVERIFY(toast.text().contains("Third notice"));
    QVERIFY(!timer->isActive());
    QTest::mouseClick(dismiss, Qt::LeftButton);
    QTRY_VERIFY(toast.isHidden());
}

void PreviewTest::theNewestMessageReplacesATimedSuccessAtOnce_data() {
    using choscordb::ToastRegion;
    using choscordb::ToastVariant;
    QTest::addColumn<std::function<void(ToastRegion&)>>("show");
    QTest::newRow("success") << std::function([](ToastRegion& toast) {
        toast.showToast("Backup complete", "Newest message", ToastVariant::Success);
    });
    QTest::newRow("failure") << std::function([](ToastRegion& toast) {
        toast.showToast("Error", "Newest message", ToastVariant::Danger);
    });
    QTest::newRow("progress") << std::function(
        [](ToastRegion& toast) { toast.showProgress("Opening", "Newest message"); });
    QTest::newRow("blocked action") << std::function([](ToastRegion& toast) {
        toast.showReplacingToast("Warning", "Newest message", ToastVariant::Warning);
    });
}

void PreviewTest::theNewestMessageReplacesATimedSuccessAtOnce() {
    QFETCH(std::function<void(choscordb::ToastRegion&)>, show);
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Connected", "Example connected.", choscordb::ToastVariant::Success);
    QTRY_VERIFY(toast.isVisible());
    show(toast);
    QVERIFY(toast.accessibleDescription().contains("Newest message"));
    toast.findChild<QAbstractButton*>("toastDismiss")->click();
    QTRY_VERIFY(toast.isHidden());
}

void PreviewTest::aSuccessThatTheUserReadsKeepsItsPlace() {
    using choscordb::ToastVariant;
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Exported", "Message under the pointer", ToastVariant::Success);
    QTRY_VERIFY(toast.isVisible());
    QEnterEvent enter(QPointF(4, 4), QPointF(4, 4), QPointF(4, 4));
    QCoreApplication::sendEvent(&toast, &enter);
    toast.showToast("Saved", "Later success", ToastVariant::Success);
    toast.showReplacingToast("Warning", "Later warning", ToastVariant::Warning);
    QVERIFY(toast.accessibleDescription().contains("Message under the pointer"));
    auto* dismiss = toast.findChild<QAbstractButton*>("toastDismiss");
    dismiss->click();
    QVERIFY(toast.accessibleDescription().contains("Later success"));
    dismiss->click();
    QVERIFY(toast.accessibleDescription().contains("Later warning"));
}

void PreviewTest::aProblemGivesTheUndoBackWhenItCloses_data() {
    QTest::addColumn<choscordb::ToastVariant>("variant");
    QTest::addColumn<bool>("dismissed");
    QTest::newRow("dismissed warning") << choscordb::ToastVariant::Warning << true;
    QTest::newRow("dismissed failure") << choscordb::ToastVariant::Danger << true;
    QTest::newRow("settled warning") << choscordb::ToastVariant::Warning << false;
    QTest::newRow("settled failure") << choscordb::ToastVariant::Danger << false;
}

void PreviewTest::aProblemGivesTheUndoBackWhenItCloses() {
    QFETCH(choscordb::ToastVariant, variant);
    QFETCH(bool, dismissed);
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    int undone = 0;
    toast.showToast("Folder deleted", "Staging", choscordb::ToastVariant::Success,
                    {"Undo", [&undone] { ++undone; }});
    QTRY_VERIFY(toast.isVisible());
    toast.showReplacingToast("Problem", "First problem", variant);
    QVERIFY(toast.accessibleDescription().contains("First problem"));
    auto* undo = toast.findChild<QPushButton*>("toastAction");
    QVERIFY(undo->isHidden());
    if (dismissed)
        toast.findChild<QAbstractButton*>("toastDismiss")->click();
    else
        toast.clearReplacingToast("First problem");
    QVERIFY(toast.accessibleDescription().contains("Folder deleted"));
    QVERIFY(undo->isVisible());
    undo->click();
    QCOMPARE(undone, 1);
    QTRY_VERIFY(toast.isHidden());
}

void PreviewTest::aSettledProblemDoesNotCoverANewerSuccess() {
    using choscordb::ToastVariant;
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showReplacingToast("Error", "Earlier failure", ToastVariant::Danger);
    toast.showReplacingToast("Error", "Settled failure", ToastVariant::Danger);
    toast.showToast("Saved", "The file was saved.", ToastVariant::Success);
    QTRY_VERIFY(toast.isVisible());
    toast.clearReplacingToast("Settled failure");
    QVERIFY(toast.accessibleDescription().contains("The file was saved."));
    toast.findChild<QAbstractButton*>("toastDismiss")->click();
    QVERIFY(toast.accessibleDescription().contains("Earlier failure"));
}

void PreviewTest::hiddenHostPreservesUnreadToasts() {
    QWidget host;
    host.resize(480, 320);
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Saved", "First hidden notice", choscordb::ToastVariant::Success);
    toast.showToast("Saved", "Second hidden notice", choscordb::ToastVariant::Success);
    QVERIFY(toast.text().contains("First hidden notice"));
    QVERIFY(!toast.findChild<QTimer*>()->isActive());
    host.show();
    QTRY_VERIFY(toast.isVisible());
    toast.findChild<QAbstractButton*>("toastDismiss")->click();
    QVERIFY(toast.text().contains("Second hidden notice"));
}

void PreviewTest::toastReadingPausesOnHoverAndFocus() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    host.activateWindow();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    toast.showToast("Saved", QString(400, 'x'), choscordb::ToastVariant::Success);
    auto* timer = toast.findChild<QTimer*>();
    QVERIFY(timer);
    QVERIFY(timer->interval() >= 26000);
    QEnterEvent enter{QPointF(), QPointF(), QPointF()};
    QApplication::sendEvent(&toast, &enter);
    QVERIFY(!timer->isActive());
    QEvent leave(QEvent::Leave);
    QApplication::sendEvent(&toast, &leave);
    QTRY_VERIFY(timer->isActive());
    auto* dismiss = toast.findChild<QAbstractButton*>("toastDismiss");
    dismiss->setFocus(Qt::TabFocusReason);
    QTRY_VERIFY(dismiss->hasFocus());
    QTRY_VERIFY(!timer->isActive());
    dismiss->clearFocus();
    QTRY_VERIFY(timer->isActive());
    QVERIFY(timer->remainingTime() > 10000);
}

void PreviewTest::longToastKeepsFullDetailsInsideReadableSurface() {
    QWidget host;
    host.resize(480, 320);
    host.show();
    choscordb::ToastRegion toast(&host);
    toast.attachTo(&host);
    const QString body = QString("backend detail ").repeated(300) + "FINAL DETAIL";
    toast.showToast("Could not save workspace", body, choscordb::ToastVariant::Danger);
    QVERIFY(host.rect().contains(toast.geometry()));
    auto* details = toast.findChild<choscordb::design::Button*>("toastDetails");
    QVERIFY(details && details->isVisible());
    details->click();
    auto* dialog = host.findChild<QDialog*>("toastDetailsDialog");
    QVERIFY(dialog && dialog->isVisible());
    auto* text = dialog->findChild<QPlainTextEdit*>();
    QVERIFY(text && text->isReadOnly());
    QVERIFY(text->toPlainText().contains(body));
    QCOMPARE(headerHeadline(*dialog), QString("Notification details"));
    QCOMPARE(sectionedSpacing(*dialog), compactSectionedSpacing());
    QCOMPARE(footerOverrides(*dialog), QString());
    QVERIFY(dialog->findChild<QPushButton*>("toastDetailsClose"));
    auto* dismiss = headerDismiss(*dialog, "toastDetailsDismiss");
    QVERIFY(dismiss);
    dismiss->click();
    QVERIFY(!dialog->isVisible());
    QVERIFY(toast.isVisible());
    QVERIFY(toast.accessibleDescription().contains("FINAL DETAIL"));
}

void PreviewTest::toastReturnsToTheCornerWhenItsDialogCloses_data() {
    QTest::addColumn<bool>("withSuccess");
    QTest::newRow("closed with success") << true;
    QTest::newRow("hidden after the notice") << false;
}

void PreviewTest::toastReturnsToTheCornerWhenItsDialogCloses() {
    QFETCH(bool, withSuccess);
    using namespace choscordb;
    QWidget host;
    host.resize(640, 480);
    host.show();
    auto* toast = windowToast(&host);
    toast->showToast("Saved", "Detail", ToastVariant::Success);
    const auto corner = toast->geometry();
    toast->findChild<QAbstractButton*>("toastDismiss")->click();
    QTRY_VERIFY(!toast->isVisible());
    DialogShell dialog(&host);
    dialog.setAppModal();
    auto* sections = dialog.createSections();
    sections->addAction(design::DialogActionRole::Primary, "Save");
    dialog.resize(host.size());
    dialog.open();
    QVERIFY(dialog.isVisible());
    if (withSuccess) {
        dialog.closeWithSuccess("Saved", "Detail");
    } else {
        toast->showToast("Saved", "Detail", ToastVariant::Success);
        QVERIFY(toast->geometry().bottom() < corner.top());
        dialog.hide();
    }
    QVERIFY(!dialog.isVisible());
    QTRY_COMPARE(toast->geometry(), corner);
}

void PreviewTest::statusLineLongErrorKeepsControlsAndFullDetails() {
    QWidget host;
    host.resize(480, 320);
    auto* layout = new QVBoxLayout(&host);
    auto* line = new choscordb::design::StatusLine(&host);
    line->setFixedWidth(400);
    layout->addWidget(line);
    auto* retry = new QPushButton("Retry", &host);
    layout->addWidget(retry);
    const QString message = QString("storage failure detail ").repeated(300) + "FINAL DETAIL";
    line->setMessage(message);
    host.show();
    QCoreApplication::processEvents();
    QVERIFY(line->height() <= 160);
    QVERIFY(retry->isVisible());
    auto* details = line->findChild<QToolButton*>("statusDetails");
    QVERIFY(details && details->isVisible());
    details->click();
    auto* dialog = host.findChild<QDialog*>("statusDetailsDialog");
    QVERIFY(dialog && dialog->isVisible());
    auto* text = dialog->findChild<QPlainTextEdit*>();
    QVERIFY(text && text->isReadOnly());
    QCOMPARE(text->toPlainText(), message);
    QCOMPARE(line->accessibleDescription(), message);
    QCOMPARE(headerHeadline(*dialog), QString("Status details"));
    QCOMPARE(sectionedSpacing(*dialog), compactSectionedSpacing());
    QCOMPARE(footerOverrides(*dialog), QString());
    QVERIFY(dialog->findChild<QPushButton*>("statusDetailsClose"));
    auto* dismiss = headerDismiss(*dialog, "statusDetailsDismiss");
    QVERIFY(dismiss);
    dismiss->click();
    QVERIFY(!dialog->isVisible());
}

void PreviewTest::toastVariantsShowTitleBodyAndUseConfiguredTimeout() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("feedback"));
    window.show();
    auto* host = window.findChild<QWidget*>("previewLight");
    QVERIFY(host);
    auto* toast = host->findChild<choscordb::ToastRegion*>("toastRegion");
    auto* seconds = host->findChild<QSpinBox*>("previewToastSeconds");
    QVERIFY(toast && seconds);
    seconds->setValue(1);
    for (const auto& variant : {"success", "warning", "danger"}) {
        auto* button = host->findChild<QPushButton*>(QString("previewToast_%1").arg(variant));
        QVERIFY(button);
        button->click();
        QTRY_VERIFY(toast->isVisible());
        QTRY_VERIFY(choscordb::design::detail::popoverOpacity(*toast) > 0.9);
        QCOMPARE(toast->property("variant").toString(), QString(variant));
        QVERIFY(toast->text().contains("font-weight:500"));
        QVERIFY(toast->text().contains("<br/>"));
        auto* timer = toast->findChild<QTimer*>();
        if (QString(variant) == "success")
            QVERIFY(timer->interval() >= 10000);
        else
            QVERIFY(!timer->isActive());
        QTest::mouseClick(toast->findChild<QAbstractButton*>("toastDismiss"), Qt::LeftButton);
        QTRY_VERIFY(toast->isHidden());
    }
    toast->showToast("Warning", "Persistent warning", choscordb::ToastVariant::Warning, 0);
    QVERIFY(toast->text().contains("Persistent warning"));
    QCOMPARE(toast->property("variant").toString(), QString("warning"));
    QTRY_VERIFY(choscordb::design::detail::popoverOpacity(*toast) > 0.9);
    QTest::qWait(1200);
    QVERIFY(toast->isVisible());
    toast->clearNotice();
    QTRY_VERIFY(choscordb::design::detail::popoverOpacity(*toast) < 0.1);
    QTRY_VERIFY(toast->isHidden());
    toast->showToast("Saved", "First", choscordb::ToastVariant::Success, 5000);
    toast->clearNotice();
    toast->showToast("Error", "Replacement", choscordb::ToastVariant::Danger, 5000);
    QTRY_VERIFY(choscordb::design::detail::popoverOpacity(*toast) > 0.9);
    QVERIFY(toast->isVisible());
    QVERIFY(toast->text().contains("Replacement"));
    QCOMPARE(toast->property("variant").toString(), QString("danger"));
}

void PreviewTest::toastPortalIsPresentInBothThemes() {
    choscordb::design::PreviewWindow window;
    QVERIFY(window.selectSpecimen("feedback"));
    window.show();
    for (const auto* name : {"previewLight", "previewDark"}) {
        auto* host = window.findChild<QWidget*>(name);
        QVERIFY(host);
        const auto& colors = choscordb::design::resolvedThemeForWidget(*host).colors;
        const auto expectedSurface =
            choscordb::design::composite(choscordb::design::withOpacity(colors.successTint, 0.2),
                                         colors.base)
                .name();
        const auto successRule =
            host->styleSheet()
                .section(QStringLiteral("QLabel#toastRegion[variant=\"success\"]"), 1)
                .section('}', 0, 0);
        QVERIFY2(successRule.contains(QStringLiteral("background-color: rgba(%1,%2,%3,255)")
                                          .arg(QColor(expectedSurface).red())
                                          .arg(QColor(expectedSurface).green())
                                          .arg(QColor(expectedSurface).blue())),
                 qPrintable(successRule));
        auto* scroll = host->findChild<QScrollArea*>("previewContentScroll");
        auto* toast = host->findChild<choscordb::ToastRegion*>("toastRegion");
        QVERIFY(scroll && toast);
        toast->showToast("Saved", "Portal specimen", choscordb::ToastVariant::Success, 0);
        QTest::qWait(200);
        QCOMPARE(toast->grab().toImage().pixelColor(3, toast->height() / 2),
                 QColor(expectedSurface));
        const auto sample =
            toast->mapTo(&window, QPoint(toast->width() - 20, toast->height() - 20));
        const auto capture = window.grab();
        const auto scale = capture.devicePixelRatioF();
        QCOMPARE(
            capture.toImage().pixelColor(qRound(sample.x() * scale), qRound(sample.y() * scale)),
            QColor(expectedSurface));
        QCOMPARE(toast->parentWidget(), scroll->viewport());
        QCOMPARE(toast->geometry().right(), scroll->viewport()->width() - 33);
        QCOMPARE(toast->geometry().bottom(), scroll->viewport()->height() - 33);
        auto* dismiss = toast->findChild<QAbstractButton*>("toastDismiss");
        QVERIFY(dismiss);
        QCOMPARE(dismiss->accessibleName(), QString("Dismiss notification"));
        QVERIFY(dismiss->isVisible());
        QVERIFY(dismiss->geometry().right() > toast->width() / 2);
        QVERIFY(dismiss->geometry().top() < toast->height() / 2);
        QVERIFY(toast->contentsRect().right() < dismiss->geometry().left());
        QTest::mouseClick(dismiss, Qt::LeftButton);
        QTRY_VERIFY(toast->isHidden());
        toast->showToast("Warning",
                         "Suggestions use loaded navigator objects. Expand nodes for "
                         "more names; large catalogs may be limited.",
                         choscordb::ToastVariant::Warning, 0);
        QVERIFY(toast->isVisible());
        QVERIFY(dismiss->isVisible());
        QCOMPARE(toast->grab().toImage().pixelColor(3, toast->height() / 2), [toast] {
            const auto& colors = choscordb::design::resolvedThemeForWidget(*toast).colors;
            return choscordb::design::composite(
                choscordb::design::withOpacity(colors.warningTint, 0.5), colors.base);
        }());
        toast->showToast("Error", "Failure", choscordb::ToastVariant::Danger, 0);
        QCOMPARE(toast->property("variant").toString(), QString("warning"));
        QTest::mouseClick(dismiss, Qt::LeftButton);
        QCOMPARE(toast->grab().toImage().pixelColor(3, toast->height() / 2), [toast] {
            const auto& colors = choscordb::design::resolvedThemeForWidget(*toast).colors;
            return choscordb::design::composite(
                choscordb::design::withOpacity(colors.dangerTint, 0.5), colors.base);
        }());
        QTest::mouseClick(dismiss, Qt::LeftButton);
        QTRY_VERIFY(toast->isHidden());
    }
}
