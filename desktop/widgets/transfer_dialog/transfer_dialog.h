#pragma once
#include "bridge/engine_adapter.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/theme.h"
#include <QList>
#include <QPointer>
#include <optional>

class QLineEdit;
namespace choscordb {
namespace design {
class Button;
class FieldValidation;
class StatusLine;
}
struct BridgeEvent;
class TransferDialog : public DialogShell {
    Q_OBJECT
  public:
    ~TransferDialog() override;
    bool isRunning() const;

  protected:
    TransferDialog(EngineAdapter* adapter, QWidget* parent);
    [[nodiscard]] design::DialogSections* createFrame(const QString& namePrefix,
                                                      const QString& title,
                                                      const QString& dismissLabel,
                                                      design::DialogSize size);
    void createFooter(const QString& startLabel, const QString& successTitle);
    [[nodiscard]] QWidget* createPathRow(QLineEdit* field, design::Button* browse,
                                         design::FieldValidation** validation);
    void closeEvent(QCloseEvent* event) override;
    void reject() override;

    [[nodiscard]] virtual Presentation presentation(ExportState state,
                                                    const QString& detail) const = 0;
    [[nodiscard]] virtual QList<QWidget*> inputs() const = 0;
    [[nodiscard]] virtual bool canStart() const;
    virtual void start() = 0;
    virtual void cancel();
    virtual void updateActions();
    virtual void handleEvent(const BridgeEvent& event);
    virtual void handleRunEvent(const QString& kind, const BridgeEvent& event) = 0;
    virtual void runEnded();

    [[nodiscard]] bool confirmExecution(const QString& safety, const SqlSelection& range,
                                        design::FieldValidation* validation);
    bool apply(ExportEvent event, const QString& detail = {});
    void showState(const QString& detail = {});
    void launched(std::optional<quint64> run, const QString& submitError,
                  const QString& detail = {});
    void settle(ExportEvent event, const QString& detail = {});
    void settleFailure(const BridgeEvent& event, const QString& failure,
                       const QString& cancelled = {});

    [[nodiscard]] EngineAdapter* adapter() const { return adapter_; }
    [[nodiscard]] ExportState state() const { return state_; }
    [[nodiscard]] std::optional<quint64> run() const { return run_; }
    [[nodiscard]] design::StatusLine* statusLine() const { return statusLine_; }
    void closeWhenSettled() { closeAfter_ = true; }

  private:
    bool cancelBeforeClose();
    QPointer<EngineAdapter> adapter_;
    design::DialogSections* sections_ = nullptr;
    std::optional<quint64> run_;
    ExportState state_ = ExportState::Idle;
    bool closeAfter_ = false;
    QString namePrefix_;
    QString startLabel_;
    QString successTitle_;
    design::StatusLine* statusLine_ = nullptr;
    design::Button* cancel_ = nullptr;
    design::Button* start_ = nullptr;
};
}
