#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/transfer_dialog/transfer_dialog.h"
#include <QStringList>
#include <optional>

class QComboBox;
class QFormLayout;
class QLabel;
class QLineEdit;
namespace choscordb {
namespace design {
class Button;
class FieldValidation;
}
struct BridgeEvent;
class ExportDialog final : public TransferDialog {
    Q_OBJECT
  public:
    explicit ExportDialog(EngineAdapter* adapter, QWidget* parent = nullptr);
    void setQuery(quint64 query);
    void setResultViewActive(bool active);
    void clearQuery();
    void startExportToDialect(const QString& path, const QString& format, const QStringList& table,
                              const QString& dialect);
  signals:
    void exportRunningChanged(bool running);

  private:
    Presentation presentation(ExportState state, const QString& detail) const override;
    QList<QWidget*> inputs() const override;
    void start() override;
    void handleRunEvent(const QString& kind, const BridgeEvent& event) override;
    bool canStart() const override;
    void cancel() override;
    void updateActions() override;
    void runEnded() override;
    std::optional<quint64> query_;
    std::optional<quint64> exportQuery_;
    quint64 submissionToken_ = 0;
    QString submissionError_;
    QComboBox* format_;
    QComboBox* dialect_;
    QLineEdit* destination_;
    QLineEdit* schema_;
    QLineEdit* table_;
    QFormLayout* form_ = nullptr;
    QLabel* identifierHelp_ = nullptr;
    design::Button* browse_ = nullptr;
    QLabel* scope_;
    design::FieldValidation *formatValidation_, *destinationValidation_, *dialectValidation_,
        *tableValidation_;
};
}
