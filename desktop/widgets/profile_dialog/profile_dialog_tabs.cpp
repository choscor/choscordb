#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/tabs/segmented_control.h"
#include "design_system/theme.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include <QButtonGroup>
#include <QCheckBox>
#include <QComboBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QResizeEvent>
#include <QSpinBox>
#include <QVBoxLayout>
namespace choscordb {
namespace {
class HelpText final : public QLabel {
  public:
    HelpText(const QString& text, QWidget* parent) : QLabel(text, parent) {
        setProperty("designRole", "description");
        setTextFormat(Qt::PlainText);
        setWordWrap(true);
        setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Fixed);
    }
    QSize sizeHint() const override { return {fontMetrics().horizontalAdvance(text()), lines()}; }
    QSize minimumSizeHint() const override { return {1, lines()}; }
    bool hasHeightForWidth() const override { return false; }

  protected:
    void resizeEvent(QResizeEvent* event) override {
        QLabel::resizeEvent(event);
        if (event->oldSize().width() != width())
            updateGeometry();
    }

  private:
    int lines() const { return heightForWidth(width()); }
};
}
void ProfileDialog::createTabs() {
    auto* row = new QWidget(form_);
    auto* rowLayout = new QVBoxLayout(row);
    const int gap = design::spacing(design::Spacing::Two);
    rowLayout->setContentsMargins(0, gap, 0, gap);
    auto* tabs = new design::SegmentedControl(row);
    tabs->setObjectName("profileTabs");
    rowLayout->addWidget(tabs);
    tabs_ = new QButtonGroup(this);
    const auto add = [&](Tab tab, const QString& title, const char* object) {
        auto* button = new design::Button(title, tabs);
        button->setObjectName(object);
        tabs->addTextSegment(button);
        tabs_->addButton(button, int(tab));
        connect(button, &QPushButton::clicked, this, [this, tab] { setTab(tab); });
    };
    add(Tab::General, tr("General"), "profileTabGeneral");
    add(Tab::Ssl, tr("SSL"), "profileTabSsl");
    add(Tab::Ssh, tr("SSH tunnel"), "profileTabSsh");
    add(Tab::Labels, tr("Labels and safety"), "profileTabLabels");
    tabs_->button(int(tab_))->setChecked(true);
    formLayout_->addRow(row);
}

void ProfileDialog::setTab(Tab tab) {
    tab_ = tab;
    tabs_->button(int(tab))->setChecked(true);
    updateRowVisibility();
}

QWidget* ProfileDialog::rowFor(QWidget* field) const {
    auto* row = field;
    while (row && !rowTabs_.contains(row))
        row = row->parentWidget();
    return row;
}

void ProfileDialog::showTabFor(QWidget* field) {
    const auto found = rowTabs_.constFind(rowFor(field));
    if (found != rowTabs_.cend())
        setTab(*found);
}

void ProfileDialog::updateTabs() {
    const bool server = EngineAdapter::profileDriverForm(driver_->currentData().toString()).server;
    tabs_->button(int(Tab::Ssl))->setVisible(server);
    tabs_->button(int(Tab::Ssh))->setVisible(server);
    if (!server && (tab_ == Tab::Ssl || tab_ == Tab::Ssh))
        setTab(Tab::General);
    else
        updateRowVisibility();
}

void ProfileDialog::addTabRow(Tab tab, const QString& label, QWidget* row, design::FieldNeed need) {
    rowTabs_.insert(row, tab);
    if (label.isEmpty())
        formLayout_->addRow(QString(), row);
    else
        sections_->addFormRow(formLayout_, label, row, need);
}

QLabel* ProfileDialog::addHelpRow(Tab tab, const QString& text) {
    auto* row = new QWidget(form_);
    auto* layout = new QVBoxLayout(row);
    layout->setContentsMargins(0, 0, 0, design::spacing(design::Spacing::One));
    layout->setSpacing(design::spacing(design::Spacing::OneHalf));
    auto* help = new HelpText(text, row);
    layout->addWidget(help);
    addTabRow(tab, {}, row);
    return help;
}

QWidget* ProfileDialog::fileRow(QLineEdit* field, const char* browseName, const QString& title) {
    auto* row = new QWidget(form_);
    auto* layout = new QHBoxLayout(row);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::Two));
    layout->addWidget(validated(field));
    auto* browse = new design::Button(tr("Browse…"), row);
    browse->setObjectName(browseName);
    browse->setAccessibleName(tr("Browse for %1").arg(title));
    browse->setVariant(design::ButtonVariant::Outline);
    layout->addWidget(browse, 0, Qt::AlignTop);
    row->setFocusProxy(field);
    connect(browse, &QPushButton::clicked, this, [this, field, title] {
        const auto revision = revision_;
        const auto token = token_;
        const auto path = QFileDialog::getOpenFileName(this, title, field->text());
        if (path.isEmpty() || busy_ || revision_ != revision || token_ != token)
            return;
        field->setText(path);
        touch();
    });
    return row;
}

QWidget* ProfileDialog::hostPortRow(QWidget* host, QSpinBox* port) {
    auto* row = new QWidget(form_);
    auto* layout = new QHBoxLayout(row);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::Three));
    layout->addWidget(host, 1, Qt::AlignTop);
    auto* caption = new QLabel(tr("Port"), row);
    caption->setProperty("designRole", "formLabel");
    caption->setMinimumHeight(design::dimension(design::Dimension::Control));
    caption->setBuddy(port);
    port->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
    layout->addWidget(caption, 0, Qt::AlignTop);
    layout->addWidget(port, 0, Qt::AlignTop);
    row->setFocusProxy(host);
    return row;
}

void ProfileDialog::setChoices(QComboBox* box, const QList<CodeLabel>& choices) {
    QStringList codes, shown;
    for (const auto& choice : choices)
        codes.append(choice.code);
    for (int index = 0; index < box->count(); ++index)
        shown.append(box->itemData(index).toString());
    if (codes == shown)
        return;
    const QSignalBlocker blocker(box);
    const auto previous = box->currentData();
    box->clear();
    for (const auto& choice : choices)
        box->addItem(choice.label, choice.code);
    box->setCurrentIndex(std::max(0, box->findData(previous)));
}

void ProfileDialog::orderFocus() {
    QList<QWidget*> order;
    QList<std::pair<QWidget*, QWidget*>> proxies;
    for (int row = 0; row < formLayout_->rowCount(); ++row) {
        const auto* field = formLayout_->itemAt(row, QFormLayout::FieldRole);
        if (!field)
            field = formLayout_->itemAt(row, QFormLayout::SpanningRole);
        if (!field || !field->widget())
            continue;
        auto controls = field->widget()->findChildren<QWidget*>();
        controls.prepend(field->widget());
        for (auto* control : controls) {
            auto* proxy = control->focusProxy();
            const bool wraps = proxy && control->isAncestorOf(proxy);
            if (control->window() != form_->window() ||
                (proxy ? !wraps : !(control->focusPolicy() & Qt::TabFocus)))
                continue;
            order.append(control);
            if (wraps)
                proxies.emplaceBack(control, proxy);
        }
    }
    for (const auto& [wrapper, proxy] : proxies) {
        wrapper->setFocusProxy(nullptr);
        wrapper->setFocusPolicy(Qt::StrongFocus);
    }
    for (qsizetype index = 1; index < order.size(); ++index)
        QWidget::setTabOrder(order[index - 1], order[index]);
    for (const auto& [wrapper, proxy] : proxies) {
        wrapper->setFocusPolicy(Qt::NoFocus);
        wrapper->setFocusProxy(proxy);
    }
}

void ProfileDialog::updateRowVisibility() {
    if (!safety_)
        return;
    const auto form = EngineAdapter::profileDriverForm(driver_->currentData().toString());
    const auto show = [this](QWidget* field, bool applies) {
        auto* row = rowFor(field);
        formLayout_->setRowVisible(row, applies && rowTabs_.value(row) == tab_);
    };
    for (auto* row : sqliteRows_)
        show(row, !form.server);
    for (auto* row : serverRows_)
        show(row, form.server);
    show(connectBy_, form.server && !form.connectBy.isEmpty());
    show(databaseHelp_, form.server && !form.databaseRequired);
    const bool tls = form.server && tlsEnabled_->isChecked();
    const bool files = tls && form.certificateFiles;
    const bool identity = !tlsClientIdentity_->text().isEmpty();
    show(tlsEnabled_, form.server);
    show(tlsOffHelp_, form.server && !tls);
    show(tlsMode_, tls);
    show(tlsModeHelp_, tls);
    show(tlsNote_, tls && !form.tlsNote.isEmpty());
    for (auto* row : rootCertificateRows_)
        show(row, files && tlsChecksCertificate_);
    for (auto* row : tlsClientRows_)
        show(row, files);
    show(tlsSecret_, files && identity);
    const bool ssh = form.server && sshEnabled_->isChecked();
    const auto authentication = sshAuthentication_->currentData().toString();
    const bool key = authentication == "public_key";
    const bool inlineKey = key && sshIdentitySource_->currentData() == "inline";
    for (auto* row : sshRows_)
        show(row, ssh);
    show(sshIdentitySource_, ssh && key);
    show(sshIdentityFile_, ssh && key && !inlineKey);
    show(sshPrivateKey_, ssh && inlineKey);
    show(sshPrivateKeyHelp_, ssh && inlineKey);
    show(sshSecret_, ssh && authentication != "agent");
    for (auto* row : QList<QWidget*>{environment_, color_, safety_})
        show(row, true);
    show(environmentLabel_, environment_->currentData().toString() ==
                                EngineAdapter::profileTagOptions().labelledEnvironment);
    design::DialogSections::alignFormLabels(formLayout_);
}
}
