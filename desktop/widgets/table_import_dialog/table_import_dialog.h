#pragma once
#include "bridge/engine_adapter.h"
#include "widgets/transfer_dialog/transfer_dialog.h"
#include <QTimer>

class QCheckBox;
class QComboBox;
class QFormLayout;
class QLabel;
class QLineEdit;
class QPlainTextEdit;
class QStandardItemModel;
class QTableView;
class QWidget;
namespace choscordb {
namespace design {
class Button;
class FieldValidation;
}
struct BridgeEvent;
class TableImportDialog final : public TransferDialog {
    Q_OBJECT
  public:
    TableImportDialog(EngineAdapter* adapter, quint64 connection, TableImportRequest request,
                      const QString& targetName, QWidget* parent = nullptr);

  signals:
    void imported(quint64 connection);

  private:
    Presentation presentation(ExportState state, const QString& detail) const override;
    QList<QWidget*> inputs() const override;
    void start() override;
    void handleRunEvent(const QString& kind, const BridgeEvent& event) override;
    bool canStart() const override;
    RecoveryHint recovery() const override;
    void updateActions() override;
    void handleEvent(const BridgeEvent& event) override;
    struct MappingRow {
        QString target;
        QCheckBox* include = nullptr;
        QLineEdit* name = nullptr;
        QComboBox* source = nullptr;
    };
    TableImportRequest request() const;
    void nameFields();
    void reviewFile();
    void refreshPreview();
    void rebuildMapping();
    void updateReview();
    quint64 connection_;
    TableImportRequest base_;
    quint64 targetToken_ = 0;
    QStringList fileColumns_;
    QStringList tableColumns_;
    QString qualifiedName_;
    QStringList keyColumns_;
    QString targetError_;
    QList<MappingRow> mapping_;
    QTimer previewTimer_;
    QLineEdit* path_;
    design::Button* browse_ = nullptr;
    QComboBox* format_;
    QComboBox* encoding_;
    QLineEdit* delimiter_;
    QLineEdit* quote_;
    QLineEdit* nullText_;
    QCheckBox* header_;
    QLineEdit* tableName_;
    QComboBox* conflict_;
    QStandardItemModel* previewModel_;
    QTableView* preview_;
    QLabel* previewSummary_ = nullptr;
    QWidget* mappingFields_;
    QFormLayout* sourceForm_ = nullptr;
    QFormLayout* mappingForm_ = nullptr;
    QPlainTextEdit* sqlPreview_;
    design::FieldValidation* validation_ = nullptr;
};
}
