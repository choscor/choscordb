#pragma once
#include <QLabel>
#include <QResizeEvent>

namespace choscordb {
class HelpText final : public QLabel {
  public:
    HelpText(const QString& text, QWidget* parent) : QLabel(text, parent) {
        setProperty("designRole", "description");
        setTextFormat(Qt::PlainText);
        setWordWrap(true);
        setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Fixed);
    }
    QSize sizeHint() const override { return {fontMetrics().horizontalAdvance(text()), lines()}; }
    QSize minimumSizeHint() const override { return {1, lines()}; }
    bool hasHeightForWidth() const override { return false; }

  protected:
    void resizeEvent(QResizeEvent* event) override {
        QLabel::resizeEvent(event);
        if (event->oldSize().width() != width())
            updateGeometry();
    }

  private:
    int lines() const { return heightForWidth(width()); }
};
}
