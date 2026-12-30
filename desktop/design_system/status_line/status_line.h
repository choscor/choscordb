#pragma once

#include <QList>
#include <QMargins>
#include <QPoint>
#include <QPointer>
#include <QString>
#include <QWidget>
#include <optional>

class QLabel;
class QPushButton;

class QHBoxLayout;
class QToolButton;
class QDialog;
class QPlainTextEdit;
class QTimer;

namespace choscordb::design {
class Spinner;

class StatusLine final : public QWidget {
    Q_OBJECT
  public:
    explicit StatusLine(QWidget* parent = nullptr);
    enum class State { Neutral, Success, Error, Warning };
    void setState(State state);
    struct Fields {
        QLabel* source = nullptr;
        QLabel* outcome = nullptr;
        QLabel* duration = nullptr;
        QLabel* page = nullptr;
        QLabel* rows = nullptr;
        QPushButton* previous = nullptr;
        QPushButton* next = nullptr;
    };
    struct Content {
        QString source, outcome, duration, memory, page, rows;
    };
    void setInset(const QMargins& outer = {});
    void configure(const Fields& fields, bool centered = false);
    void setContent(const Content& content, State state);
    QWidget* pagingWidget() const { return paging_; }
    void setLeadingWidget(QWidget* widget);
    void setPendingWidget(QWidget* widget);
    State state() const { return state_; }
    void setAvailable(bool available);
    void setNeutral(bool neutral = true);
    void setMessage(const QString& message);
    void clearNotice();
    void showNotice(const QString& message, int expiryMs);
    void setBusy(bool busy);
    void showInfo(const QString& message);
    void showProgress(const QString& message);
    void showError(const QString& message);
    void showSuccess(const QString& message);
    void clearReport();

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;
    bool event(QEvent* event) override;
    void changeEvent(QEvent* event) override;
    void resizeEvent(QResizeEvent* event) override;
    void paintEvent(QPaintEvent* event) override;

  private:
    void refreshAppearance();
    [[nodiscard]] int leadingWidth() const;
    [[nodiscard]] int pendingWidth() const;
    void fitContent();
    bool fitContent(bool reserveDetails);
    void refreshContentDescription();
    void refreshDetailsVisibility();
    void openDetails();
    Fields fields_;
    Content values_;
    bool inset_ = false;
    QMargins outer_;
    bool centered_ = false;
    bool configured_ = false;
    QList<QPoint> separators_;
    QWidget* paging_ = nullptr;
    QWidget* leading_ = nullptr;
    int leadingWidth_ = 0;
    QWidget* pending_ = nullptr;
    int pendingWidth_ = 0;
    QHBoxLayout* content_ = nullptr;
    QLabel* message_ = nullptr;
    Spinner* loading_ = nullptr;
    QToolButton* details_ = nullptr;
    QPointer<QDialog> detailsDialog_;
    QPointer<QPlainTextEdit> detailsText_;
    QString fullMessage_;
    QString feedbackMessage_;
    QTimer* noticeExpiry_ = nullptr;
    QString notice_;
    std::optional<State> noticeState_;
    State state_ = State::Neutral;
    bool refreshing_ = false;
};

void setStatusTone(QWidget* label, StatusLine::State state);

}
