#pragma once

#include <QObject>
#include <QPointer>

#include "design_system/metrics/metrics.h"

class QDialog;
class QWidget;

namespace choscordb::design {

class DialogPresentation final : public QObject {
  public:
    enum class Placement { Center, RightEdge, TopCenter };
    explicit DialogPresentation(QDialog& dialog, Placement placement = Placement::Center);
    ~DialogPresentation() override;
    void makeModal();
    void setSheetWidth(int width);
    static QDialog* activeDialog(QWidget* owner = nullptr);
    void shown();
    void hidden();

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    void center();
    [[nodiscard]] bool contains(const QWidget* widget) const;
    void scheduleCenter();
    void takeFocusFrom(QWidget* outside);
    QDialog& dialog_;
    Placement placement_;
    int sheetWidth_ = dimension(Dimension::SheetWidth);
    QPointer<QWidget> owner_;
    QPointer<QWidget> anchor_;
    QPointer<QWidget> backdrop_;
    QPointer<QWidget> previousFocus_;
    QPointer<QWidget> outsideFocus_;
    bool centerPending_ = false;
    bool active_ = false;
};

void paintDialogSurface(QWidget& widget, bool drawBorder = true,
                        Radius corner = Radius::ExtraLarge);

}
