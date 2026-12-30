#pragma once
#include "bridge/engine_adapter.h"
#include <QPointer>
#include <QWidget>

class QLabel;
class QProgressBar;
class QTimer;

namespace choscordb {
class DriverEngineStatus final : public QWidget {
    Q_OBJECT
  public:
    DriverEngineStatus(EngineAdapter* adapter, const QString& objectPrefix, QWidget* parent);
    void setDriver(const QString& driver);
    const DriverEngine& engine() const { return engine_; }
    void download();
    void cancel();

  signals:
    void changed();

  private:
    void show(const DriverEngine& engine);
    void refresh();
    QPointer<EngineAdapter> adapter_;
    QString driver_;
    DriverEngine engine_;
    QLabel* text_ = nullptr;
    QProgressBar* progress_ = nullptr;
    QTimer* poll_ = nullptr;
};
}
