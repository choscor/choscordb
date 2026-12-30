#pragma once
#include "bridge/engine_adapter.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include <QPointer>
#include <optional>

class QButtonGroup;
class QCheckBox;
class QComboBox;
class QLineEdit;
class QStackedWidget;
class QTableView;
namespace choscordb {
namespace design {
class Button;
class DialogSections;
class FieldValidation;
class StatusLine;
class Text;
}
struct BridgeEvent;
class DataSearchModel;
struct DataSearchTarget {
    quint64 connection = 0;
    QString name;
};
class DataSearchDialog final : public DialogShell {
    Q_OBJECT
  public:
    DataSearchDialog(EngineAdapter* adapter, DataSearchTarget target, QWidget* parent = nullptr);
    ~DataSearchDialog() override;
    [[nodiscard]] quint64 connection() const { return target_.connection; }
    void showScopes(const QList<DataSearchScope>& scopes);
    void reject() override;

  signals:
    void openRequested(quint64 connection, const QString& sql, const QString& title);

  private:
    enum class Page { Matches, Gaps };
    void createForm(design::DialogSections& sections);
    void createResults(design::DialogSections& sections);
    void createFooter(design::DialogSections& sections);
    [[nodiscard]] QTableView* createTable(DataSearchModel* model, const QString& name,
                                          const QString& label, int stretchColumn);
    [[nodiscard]] DataSearchRequest request() const;
    void clearResults();
    void start();
    void cancel();
    void openMatch();
    void handleEvent(const BridgeEvent& event);
    void finish(const BridgeEvent& event);
    void updateActions();
    void updateResults();
    QPointer<EngineAdapter> adapter_;
    DataSearchTarget target_;
    QList<DataSearchScope> scopes_;
    std::optional<quint64> search_;
    QLineEdit* text_;
    QComboBox *mode_, *scope_, *timeLimit_;
    QCheckBox *matchCase_, *includeViews_;
    design::FieldValidation* validation_ = nullptr;
    QButtonGroup* pages_ = nullptr;
    QStackedWidget* results_ = nullptr;
    design::Text* placeholder_ = nullptr;
    DataSearchModel *matches_, *gaps_;
    QTableView *matchTable_ = nullptr, *gapTable_ = nullptr;
    design::StatusLine* status_ = nullptr;
    design::Button *open_ = nullptr, *close_ = nullptr, *start_ = nullptr;
};
}
