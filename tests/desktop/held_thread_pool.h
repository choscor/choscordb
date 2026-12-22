#pragma once

#include <QSemaphore>
#include <QThreadPool>

class HeldThreadPool {
  public:
    HeldThreadPool() : workers_(pool_->maxThreadCount()) {
        for (int worker = 0; worker < workers_; ++worker)
            pool_->start([this] {
                started_.release();
                allowed_.acquire();
            });
        started_.acquire(workers_);
    }
    ~HeldThreadPool() {
        release();
        pool_->waitForDone();
    }
    HeldThreadPool(const HeldThreadPool&) = delete;
    HeldThreadPool& operator=(const HeldThreadPool&) = delete;
    void release() { allowed_.release(workers_); }

  private:
    QThreadPool* pool_ = QThreadPool::globalInstance();
    int workers_;
    QSemaphore started_;
    QSemaphore allowed_;
};
