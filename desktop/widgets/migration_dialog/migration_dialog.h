#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/transfer_dialog/transfer_dialog.h"

class QComboBox;
class QFormLayout;
class QPlainTextEdit;
namespace choscordb {
namespace design {
class FieldValidation;
}
class TableChecklist;
struct BridgeEvent;
struct MigrationTarget {
    quint64 connection = 0;
    QString name;
    QString safety;
};
struct MigrationSource {
    quint64 connection = 0;
    QString name;
    QList<TableExportObject> tables;
};
class MigrationDialog final : public TransferDialog {
    Q_OBJECT
  public:
    MigrationDialog(EngineAdapter* adapter, MigrationSource source, QList<MigrationTarget> targets,
                    QWidget* parent = nullptr);

  signals:
    void tablesCopied(quint64 target);

  private:
    Presentation presentation(ExportState state, const QString& detail) const override;
    QList<QWidget*> inputs() const override;
    bool canStart() const override;
    bool staysOpen() const override;
    void start() override;
    void handleRunEvent(const QString& kind, const BridgeEvent& event) override;
    void showNotes(const QStringList& notes);
    MigrationSource source_;
    QList<MigrationTarget> targets_;
    TableChecklist* tables_;
    QComboBox* target_;
    QPlainTextEdit* notes_;
    QFormLayout* form_ = nullptr;
    design::FieldValidation* tablesValidation_ = nullptr;
    design::FieldValidation* targetValidation_ = nullptr;
};
}
