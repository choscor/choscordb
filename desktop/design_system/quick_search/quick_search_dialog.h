#pragma once

#include "design_system/dialog_presentation/dialog_presentation.h"
#include "design_system/icons.h"
#include "design_system/panel_state/panel_state.h"

#include <QDialog>
#include <QKeySequence>
#include <QList>
#include <QString>
#include <QWidget>

class QLabel;
class QLineEdit;
class QListWidget;

namespace choscordb::design {

class Spinner;

struct QuickSearchResult final {
    QString type;
    QString title;
    QString context;
    QString id;
    Icon icon = Icon::Search;
};

class QuickSearchResultRow final : public QWidget {
  public:
    explicit QuickSearchResultRow(const QuickSearchResult& result, QWidget* parent = nullptr);
    void refreshAppearance();

  protected:
    void changeEvent(QEvent* event) override;
    void resizeEvent(QResizeEvent* event) override;
    void showEvent(QShowEvent* event) override;

  private:
    Icon iconRole_;
    QLabel* iconLabel_ = nullptr;
    QLabel* titleLabel_ = nullptr;
    QLabel* separatorLabel_ = nullptr;
    QLabel* detailLabel_ = nullptr;
    bool refreshing_ = false;
};

class QuickSearchDialog final : public QDialog {
    Q_OBJECT
  public:
    explicit QuickSearchDialog(QWidget* parent, int maxQueryCharacters = 128);
    ~QuickSearchDialog() override;

    [[nodiscard]] QString query() const;
    [[nodiscard]] QList<QuickSearchResult> results() const;
    [[nodiscard]] QString selectedResultId() const;
    void setResults(const QList<QuickSearchResult>& results);
    void setStatus(const QString& message);
    void setSearchState(PanelStateKind kind, const QString& message, bool busy);
    void setPurpose(const QString& name, const QString& placeholder);
    void setReopenShortcut(const QKeySequence& shortcut);

  public slots:
    void openSearch();

  signals:
    void queryChanged(const QString& query);
    void activated(const QString& id);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;
    bool event(QEvent* event) override;
    void changeEvent(QEvent* event) override;
    void paintEvent(QPaintEvent* event) override;
    void showEvent(QShowEvent* event) override;
    void hideEvent(QHideEvent* event) override;

  private:
    void activateCurrent();
    void updateSelectedAccessibility();
    [[nodiscard]] QWidget* createHeader(int maxQueryCharacters);
    [[nodiscard]] QWidget* createFooter();
    void updateStatus();
    void refreshSearchIcon();
    void fitHeight(int width);

    DialogPresentation presentation_;
    QLabel* searchIcon_ = nullptr;
    QLineEdit* input_ = nullptr;
    QListWidget* list_ = nullptr;
    QLabel* status_ = nullptr;
    Spinner* busy_ = nullptr;
    Text* placeholder_ = nullptr;
    QList<QuickSearchResult> results_;
    bool filling_ = false;
    bool choseRow_ = false;
    QString statusMessage_;
    QString searchMessage_;
    QKeySequence reopenShortcut_;
};

}
