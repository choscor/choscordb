#pragma once

#include <QSet>
#include <QWidget>

class QFormLayout;
class QHBoxLayout;
class QScrollArea;
class QVBoxLayout;
class QString;

namespace choscordb::design {
class Button;
class StatusLine;
class Text;
struct ResolvedTheme;

enum class DialogActionRole { Primary, Destructive, Dismiss, Utility, DestructiveUtility };
enum class FieldNeed { Required, Optional };

class DialogSections : public QWidget {
    Q_OBJECT
  public:
    explicit DialogSections(QWidget* parent = nullptr);
    QHBoxLayout* headerLayout() const;
    QVBoxLayout* bodyLayout() const;
    Text* addHeading(const QString& title);
    Text* addHeader(const QString& title, const QString& dismissName,
                    const QString& dismissObjectName = {});
    Button* addDismissButton(const QString& accessibleName);
    Button* addAction(DialogActionRole role, const QString& text);
    StatusLine* addStatusLine();
    QFormLayout* addForm(QVBoxLayout* parentLayout = nullptr);
    static void configureForm(QFormLayout* form);
    static QScrollArea* createFormScroll(QWidget* content, QWidget* parent);
    static QScrollArea* createFittedFormScroll(QWidget* content, QWidget* parent);
    static int hiddenFormHeight(const QWidget& dialog);
    void addFormRow(QFormLayout* form, const QString& label, QWidget* field,
                    FieldNeed need = FieldNeed::Required);
    static void addDataRow(QFormLayout* form, const QString& name, QWidget* field);
    void relabelFormRow(QFormLayout* form, QWidget* field, const QString& label,
                        FieldNeed need = FieldNeed::Required);
    static void alignFormLabels(QFormLayout* form);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    void rejectDialog();
    void applyCompactSpacing();
    void refreshFooter();
    QVBoxLayout* root_ = nullptr;
    QHBoxLayout* header_ = nullptr;
    QVBoxLayout* body_ = nullptr;
    int bodyBottom_ = 0;
    QWidget* footer_ = nullptr;
    QWidget* footerSeparator_ = nullptr;
    QHBoxLayout* utilities_ = nullptr;
    QHBoxLayout* decisions_ = nullptr;
    QSet<QChar> mnemonics_;
};

}
