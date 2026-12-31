#include "design_system/confirmation_dialog/confirmation_dialog.h"

#include "design_system/icons.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"

#include <QAbstractButton>
#include <QBoxLayout>
#include <QDialogButtonBox>
#include <QEvent>
#include <QGridLayout>
#include <QHideEvent>
#include <QLabel>
#include <QPushButton>
#include <QScreen>
#include <QScrollArea>
#include <QShowEvent>
#include <QStyle>

namespace choscordb {
ConfirmationDialog::ConfirmationDialog(Icon icon, const QString& title, const QString& text,
                                       StandardButtons buttons, QWidget* parent)
    : QMessageBox(icon, title, text, buttons, parent), sourceIcon_(icon), presentation_(*this) {
    setOption(QMessageBox::Option::DontUseNativeDialog);
    presentation_.makeModal();
    setAttribute(Qt::WA_TranslucentBackground);
    setAttribute(Qt::WA_WindowPropagation);
    setProperty("appDialog", true);
    setTextFormat(Qt::PlainText);
    QDialog::setWindowTitle(title);
    refreshIcon();
}
void ConfirmationDialog::open() {
    setResult(0);
    show();
}
void ConfirmationDialog::showAppMark() {
    appMark_ = true;
    refreshIcon();
}
void ConfirmationDialog::refreshIcon() {
    if (sourceIcon_ == NoIcon && !appMark_) {
        return;
    }
    const auto theme = design::resolvedThemeForWidget(*this);
    const auto role = appMark_                  ? design::Icon::AppMark
                      : sourceIcon_ == Critical ? design::Icon::Error
                                                : design::Icon::Warning;
    const auto color = sourceIcon_ == Critical  ? theme.colors.textDanger
                       : sourceIcon_ == Warning ? theme.colors.textWarning
                                                : theme.colors.textDefault;
    const auto scale = devicePixelRatioF();
    if (iconTint_ == color && iconPixmap().devicePixelRatioF() == scale) {
        return;
    }
    iconTint_ = color;
    const auto size = design::dimension(design::Dimension::IconLarge);
    setIconPixmap(design::themedIcon(role, color, size).pixmap(QSize(size, size), scale));
}
bool ConfirmationDialog::event(QEvent* event) {
    if (event->type() == QEvent::LayoutRequest && heading_) {
        const auto result = QDialog::event(event);
        if (isVisible() && (layout()->indexOf(heading_) < 0 || contentState() != preparedState_)) {
            prepareContent();
        }
        return result;
    }
    const auto result = QMessageBox::event(event);
    if (event->type() == QEvent::PaletteChange || event->type() == QEvent::StyleChange ||
        event->type() == QEvent::DevicePixelRatioChange) {
        refreshIcon();
        if (isVisible()) {
            prepareContent();
        }
    }
    return result;
}

QPushButton* ConfirmationDialog::addActionButton(const QString& text, Consequence consequence) {
    auto* action = addButton(text, AcceptRole);
    action->setProperty("confirmationConsequence",
                        consequence == Consequence::Destructive ? "destructive" : "safe");
    if (consequence == Consequence::Destructive) {
        if (!button(Cancel))
            addButton(Cancel);
        setDefaultButton(Cancel);
    } else {
        setDefaultButton(action);
    }
    return action;
}

bool ConfirmationDialog::confirm(QWidget* parent, const QString& title, const QString& text,
                                 const QString& action, Consequence consequence) {
    ConfirmationDialog dialog(consequence == Consequence::Destructive ? Warning : Question, title,
                              text, Cancel, parent);
    dialog.setTextFormat(Qt::PlainText);
    auto* accept = dialog.addActionButton(action, consequence);
    dialog.exec();
    return dialog.clickedButton() == accept;
}
bool ConfirmationDialog::confirmReplace(QWidget* parent, const QString& path) {
    return confirm(parent, tr("Replace file"), tr("Replace the existing file?\n%1").arg(path),
                   tr("Replace"), Consequence::Destructive);
}
QStringList ConfirmationDialog::contentState() const {
    const auto room =
        parentWidget() ? parentWidget()->window()->size() : screen()->availableGeometry().size();
    QStringList state = {windowTitle(), text(), informativeText(), QString::number(room.width()),
                         QString::number(room.height())};
    for (auto* button : buttons())
        state << button->text() << QString::number(buttonRole(button))
              << QString::number(button->isVisibleTo(this))
              << button->property("confirmationConsequence").toString();
    return state;
}
void ConfirmationDialog::createBody() {
    bodyScroll_ = new QScrollArea(this);
    bodyScroll_->setObjectName("confirmationBodyScroll");
    bodyScroll_->setAccessibleName(tr("Message"));
    bodyScroll_->setFrameShape(QFrame::NoFrame);
    bodyScroll_->setWidgetResizable(true);
    bodyScroll_->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    bodyScroll_->setAutoFillBackground(false);
    bodyScroll_->viewport()->setAutoFillBackground(false);
    bodyText_ = new design::Text;
    bodyText_->setObjectName("confirmationBodyText");
    bodyText_->setWordWrap(true);
    bodyText_->setAlignment(Qt::AlignLeft | Qt::AlignTop);
    bodyScroll_->setWidget(bodyText_);
    bodyText_->setAutoFillBackground(false);
}
void ConfirmationDialog::prepareContent() {
    preparedState_ = contentState();
    const int padding = design::spacing(design::Spacing::Six);
    setContentsMargins(0, 0, 0, 0);
    if (auto* grid = qobject_cast<QGridLayout*>(layout())) {
        if (!heading_) {
            heading_ = new QLabel(this);
            heading_->setObjectName("confirmationHeading");
            heading_->setProperty("designRole", "heading");
            heading_->setTextFormat(Qt::PlainText);
            heading_->setWordWrap(true);
        }
        if (!bodyScroll_)
            createBody();
        const auto body =
            informativeText().isEmpty() ? text() : text() + "\n\n" + informativeText();
        bodyText_->setText(body);
        bodyText_->setAccessibleName(body);
        if (auto* original = findChild<QLabel*>("qt_msgbox_label")) {
            const int index = grid->indexOf(original);
            if (index >= 0) {
                int row = 0, column = 0, rows = 0, columns = 0;
                grid->getItemPosition(index, &row, &column, &rows, &columns);
                delete grid->takeAt(index);
                grid->addWidget(bodyScroll_, row, column, rows, columns);
            }
            original->hide();
        }
        if (auto* informative = findChild<QLabel*>("qt_msgbox_informativelabel")) {
            informative->hide();
        }
        bodyScroll_->show();
        heading_->setText(windowTitle());
        if (grid->indexOf(heading_) < 0) {
            struct Cell {
                QLayoutItem* item;
                int row;
                int column;
                int rows;
                int columns;
            };
            QList<Cell> cells;
            const int columns = qMax(1, grid->columnCount());
            while (grid->count() > 0) {
                Cell cell{};
                grid->getItemPosition(0, &cell.row, &cell.column, &cell.rows, &cell.columns);
                cell.item = grid->takeAt(0);
                cells.append(cell);
            }
            for (const auto& cell : cells) {
                if (cell.column == 1 && cell.item->spacerItem()) {
                    delete cell.item;
                    continue;
                }
                const int row = cell.row + 1 - (cell.row >= 2 ? 1 : 0);
                const int rows = cell.row == 0 && cell.rows > 1 ? cell.rows - 1 : cell.rows;
                const int column = cell.column > 1 ? cell.column - 1 : cell.column;
                grid->addItem(cell.item, row, column, rows, cell.columns, cell.item->alignment());
            }
            grid->addWidget(heading_, 0, 0, 1, qMax(1, columns - 1));
        }
        grid->setContentsMargins(padding, padding, padding, padding);
        grid->setSpacing(design::spacing(design::Spacing::Four));
        grid->setHorizontalSpacing(design::spacing(design::Spacing::Three));
        heading_->show();
    }
    for (auto* button : buttons()) {
        const auto role = buttonRole(button);
        const bool affirmative = role == AcceptRole || role == YesRole;
        const bool destructive =
            role == DestructiveRole || button->property("confirmationConsequence") == "destructive";
        button->setProperty("primary", affirmative);
        button->setProperty("variant", destructive   ? "destructive"
                                       : affirmative ? "default"
                                                     : "outline");
        button->style()->unpolish(button);
        button->style()->polish(button);
    }
    const int screenHeight = screen()->availableGeometry().height() - 32;
    const int availableHeight =
        parentWidget() ? qMin(screenHeight, parentWidget()->window()->height() - 32) : screenHeight;
    if (auto* buttonBox = findChild<QDialogButtonBox*>()) {
        if (auto* row = qobject_cast<QBoxLayout*>(buttonBox->layout())) {
            row->setSpacing(design::spacing(design::Spacing::Two));
            for (int i = 1; i + 1 < row->count(); ++i) {
                if (row->itemAt(i - 1)->widget() && row->itemAt(i + 1)->widget()) {
                    if (auto* spacer = row->itemAt(i)->spacerItem()) {
                        spacer->changeSize(0, 0, QSizePolicy::Fixed, QSizePolicy::Minimum);
                    }
                }
            }
            row->invalidate();
        }
    }
    const int maximumWidth = parentWidget() ? qMax(1, parentWidget()->window()->width() - 32)
                                            : screen()->availableGeometry().width() - 32;
    int width = qMin(design::dialogInitialSize(design::DialogSize::Short).width(), maximumWidth);
    setFixedWidth(width);
    if (auto* buttonBox = findChild<QDialogButtonBox*>()) {
        buttonBox->setOrientation(Qt::Horizontal);
        int buttonsWidth = 0;
        for (auto* button : buttons()) {
            if (button->isVisibleTo(this))
                buttonsWidth += button->sizeHint().width() +
                                (buttonsWidth ? design::spacing(design::Spacing::Two) : 0);
        }
        layout()->activate();
        const int neededWidth = width - buttonBox->width() + buttonsWidth;
        if (neededWidth > width) {
            width = qMin(neededWidth, maximumWidth);
            setFixedWidth(width);
        }
        if (neededWidth > width)
            buttonBox->setOrientation(Qt::Vertical);
    }
    if (bodyScroll_) {
        layout()->invalidate();
        layout()->activate();
        const int bodyWidth = qMax(1, bodyScroll_->maximumViewportSize().width());
        const int naturalHeight = bodyText_->heightForWidth(bodyWidth);
        const int maximumHeight = qMax(40, availableHeight / 2);
        bodyScroll_->setVerticalScrollBarPolicy(
            naturalHeight > maximumHeight ? Qt::ScrollBarAsNeeded : Qt::ScrollBarAlwaysOff);
        bodyScroll_->setFixedHeight(qMin(naturalHeight, maximumHeight));
    }
    if (layout()) {
        layout()->invalidate();
        layout()->activate();
    }
    const int contentHeight = layout() && layout()->hasHeightForWidth()
                                  ? layout()->totalHeightForWidth(width)
                              : layout() ? layout()->totalSizeHint().height()
                                         : sizeHint().height();
    setFixedSize(width, qMax(1, qMin(contentHeight, availableHeight)));
}
void ConfirmationDialog::showEvent(QShowEvent* event) {
    QMessageBox::showEvent(event);
    refreshIcon();
    prepareContent();
    presentation_.shown();
}
void ConfirmationDialog::hideEvent(QHideEvent* event) {
    QMessageBox::hideEvent(event);
    presentation_.hidden();
}
void ConfirmationDialog::paintEvent(QPaintEvent*) {
    design::paintDialogSurface(*this);
}
}
