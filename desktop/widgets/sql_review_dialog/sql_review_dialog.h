#pragma once
#include <QDialog>
#include <QString>
#include <cstdint>
#include <memory>

class QWidget;
namespace choscordb {
enum class SqlReviewDefault : uint8_t { Accept, Cancel };
struct SqlReview {
    QString objectPrefix, title, dismiss, description, sql, accept;
    QString cancel = {};
    SqlReviewDefault initial = SqlReviewDefault::Accept;
};
[[nodiscard]] std::unique_ptr<QDialog> createSqlReview(QWidget* parent, const SqlReview& review);
[[nodiscard]] bool confirmSqlReview(QWidget* parent, const SqlReview& review);
}
