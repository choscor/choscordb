#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/transfer_dialog/transfer_dialog.h"

class QCheckBox;
class QComboBox;
class QFormLayout;
class QLineEdit;
class QWidget;
namespace choscordb {
namespace design {
class Button;
class DialogSections;
class FieldValidation;
class PathRow;
}
class TableChecklist;
struct BridgeEvent;
class TableExportDialog final : public TransferDialog {
    Q_OBJECT
  public:
    TableExportDialog(EngineAdapter* adapter, quint64 connection, TableExportRequest request,
                      QWidget* parent = nullptr);

  private:
    Presentation presentation(ExportState state, const QString& detail) const override;
    QList<QWidget*> inputs() const override;
    void start() override;
    void handleRunEvent(const QString& kind, const BridgeEvent& event) override;
    void updateActions() override;
    void createForm(design::DialogSections& sections, design::PathRow& pathRow);
    void chooseDestination();
    TableExportRequest request() const;
    quint64 connection_;
    TableExportRequest base_;
    QComboBox* format_;
    QLineEdit* delimiter_;
    QLineEdit* quote_;
    QComboBox* lineBreak_;
    QLineEdit* nullText_;
    QCheckBox* header_;
    QCheckBox* structure_;
    QCheckBox* drop_;
    QCheckBox* data_;
    QComboBox* target_;
    QLineEdit* path_;
    design::Button* browse_ = nullptr;
    QLineEdit* pattern_;
    TableChecklist* tables_;
    QFormLayout* form_ = nullptr;
    QWidget* patternHelp_ = nullptr;
    design::FieldValidation* tablesValidation_ = nullptr;
    design::FieldValidation* optionsValidation_ = nullptr;
    design::FieldValidation* validation_ = nullptr;
};
}
