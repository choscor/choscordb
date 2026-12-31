#include "widgets/sql_review_dialog/sql_review_dialog.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/fonts/fonts.h"
#include "design_system/metrics/metrics.h"
#include "design_system/modal_panel/modal_panel.h"
#include "design_system/text/text.h"
#include "design_system/text_area/text_area_style.h"
#include <QLabel>
#include <QPlainTextEdit>
#include <QVBoxLayout>
#include <memory>

namespace choscordb {
std::unique_ptr<QDialog> createSqlReview(QWidget* parent, const SqlReview& review) {
    auto box = std::make_unique<design::ModalDialog>(parent);
    box->setWindowTitle(review.title);
    auto* sections = box->createSections();
    sections->addHeader(review.title, review.dismiss,
                        review.objectPrefix + QStringLiteral("Dismiss"));
    auto* layout = sections->bodyLayout();
    layout->addWidget(design::createDescription(review.description, sections));
    auto* preview = new QPlainTextEdit(review.sql, sections);
    preview->setObjectName(review.objectPrefix + QStringLiteral("Review"));
    preview->setAccessibleName(QObject::tr("SQL statement"));
    design::configureCodePreview(*preview);
    layout->addWidget(preview);
    auto* cancel =
        sections->addAction(design::DialogActionRole::Dismiss,
                            review.cancel.isEmpty() ? QObject::tr("Cancel") : review.cancel);
    cancel->setObjectName(review.objectPrefix + QStringLiteral("Cancel"));
    auto* apply = sections->addAction(design::DialogActionRole::Primary, review.accept);
    apply->setObjectName(review.objectPrefix + QStringLiteral("Apply"));
    QObject::connect(cancel, &QPushButton::clicked, box.get(), &QDialog::reject);
    QObject::connect(apply, &QPushButton::clicked, box.get(), &QDialog::accept);
    box->resize(design::dialogInitialSize(design::DialogSize::Detail));
    if (review.initial == SqlReviewDefault::Cancel) {
        apply->setDefault(false);
        apply->setAutoDefault(false);
        cancel->setDefault(true);
        cancel->setFocus(Qt::OtherFocusReason);
    }
    return box;
}
bool confirmSqlReview(QWidget* parent, const SqlReview& review) {
    return createSqlReview(parent, review)->exec() == QDialog::Accepted;
}
}
