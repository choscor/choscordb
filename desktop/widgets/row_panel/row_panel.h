#pragma once

#include "bridge/row_panel_state.h"
#include <QModelIndex>
#include <QWidget>

class QAbstractItemModel;
class QTableView;

namespace choscordb {
namespace design {
class ResultTableDelegate;
class Text;
}
class FilterField;
class RelatedRowsView;
class RowFieldModel;

class RowPanel final : public QWidget {
    Q_OBJECT
  public:
    explicit RowPanel(const QString& name, QWidget* parent = nullptr);
    ~RowPanel() override;
    void setSource(QAbstractItemModel* source);
    void open(const QModelIndex& current);
    void hideRow();
    void choose(const QModelIndex& current);
    void setAvailable(bool available);
    [[nodiscard]] bool isOpen() const { return open_; }
    [[nodiscard]] QTableView* fields() const;
    [[nodiscard]] RelatedRowsView* related() const { return related_; }
    [[nodiscard]] QModelIndex sourceIndex(const QModelIndex& field) const;
    [[nodiscard]] QSize sizeHint() const override;

  signals:
    void fieldChosen(const QModelIndex& sourceIndex);
    void linkActivated(const QModelIndex& sourceIndex);
    void closeRequested();

  protected:
    void resizeEvent(QResizeEvent* event) override;

  private:
    class FieldView;
    void step(RowPanelState::Event event, const QModelIndex& current = {});
    void showRow(const QModelIndex& current);
    void selectField(int sourceColumn);
    void saveDraft();
    void updateContent();
    void fitLists();
    void showOpen(bool open);
    RowPanelState state_;
    RowFieldModel* model_;
    design::Text* title_;
    FilterField* filter_;
    FieldView* fields_;
    RelatedRowsView* related_;
    design::Text* placeholder_ = nullptr;
    int column_ = 0;
    bool open_ = false;
    bool available_ = true;
};
}
