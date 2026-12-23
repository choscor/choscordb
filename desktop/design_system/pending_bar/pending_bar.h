#pragma once
#include <QWidget>

class QHBoxLayout;
namespace choscordb::design {
class Button;
class Text;
class PendingBar final : public QWidget {
    Q_OBJECT
  public:
    PendingBar(const char* name, const char* summaryName, QWidget* parent);
    void returnFocusTo(QWidget* target);
    void setSummary(const QString& summary);
    Button* addStep(const QString& label, const char* name, bool redo);
    Button* addDiscard(const char* name);
    Button* addApply(const char* name);

  private:
    Button* add(const QString& text, const QString& label, const char* name);
    QHBoxLayout* layout_;
    Text* summary_;
};
}
