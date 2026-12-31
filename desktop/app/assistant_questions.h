#pragma once
#include "bridge/engine_adapter.h"
#include <QObject>
#include <QPointer>
class QDialog;
namespace choscordb {
class MainWindow;
class AssistantQuestions final : public QObject {
    Q_OBJECT
  public:
    AssistantQuestions(MainWindow* window, EngineAdapter* adapter);

  private:
    void ask(const AssistantQuestion& question);
    void close(quint64 question);
    MainWindow* window_;
    QPointer<EngineAdapter> adapter_;
    QPointer<QDialog> dialog_;
    quint64 question_ = 0;
};
}
