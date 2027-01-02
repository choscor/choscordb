#pragma once
#include "bridge/engine_adapter.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include <QTimer>

class QCheckBox;
class QComboBox;
class QFormLayout;
class QLabel;
class QLineEdit;
class QStandardItemModel;
class QTableView;

namespace choscordb {
namespace design {
class Button;
class FieldValidation;
class StatusLine;
class Text;
}
class ConnectionImportDialog final : public DialogShell {
    Q_OBJECT
  public:
    explicit ConnectionImportDialog(EngineAdapter* adapter, QWidget* parent = nullptr);

  signals:
    void savedConnectionsListed();
    void imported(const QStringList& profiles, const QStringList& folders);

  private:
    void buildSource(design::DialogSections* sections);
    void buildReview(design::DialogSections* sections);
    void buildFooter(design::DialogSections* sections);
    void followEngine();
    void followSource();
    void browse();
    void readFile();
    void reviewFile();
    void showRows(const ConnectionImport& import);
    void keepRoomForStatus();
    void fitRows();
    void selectAll(bool selected);
    void start();
    void setBusy(bool busy);
    void updateActions();
    [[nodiscard]] QList<quint32> selectedRows() const;
    EngineAdapter* adapter_;
    QList<SavedProfile> saved_;
    quint64 listToken_ = 0;
    quint64 importToken_ = 0;
    bool changingAll_ = false;
    bool listed_ = false;
    QTimer readTimer_;
    QComboBox* source_;
    QLineEdit* path_;
    QWidget* sourceFields_ = nullptr;
    QFormLayout* sourceForm_ = nullptr;
    QLineEdit* filePassword_;
    design::FieldValidation* passwordValidation_ = nullptr;
    QStandardItemModel* rows_;
    QTableView* table_;
    QLabel* notes_ = nullptr;
    QCheckBox* passwords_;
    QLabel* passwordHelp_ = nullptr;
    design::Text* passwordNote_ = nullptr;
    design::FieldValidation* validation_ = nullptr;
    design::StatusLine* statusLine_ = nullptr;
    design::Button* selectAll_ = nullptr;
    design::Button* cancel_ = nullptr;
    design::Button* import_ = nullptr;
};
}
