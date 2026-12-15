//! Outside a running application the helper and the manager return an error, never a panic.

use package_toolkit_for_rust_laravel::app::NoApplication;
use requests_for_rust_laravel::{NewRequest, RequestsApi, RequestsError, RequestsManager, requests};

#[tokio::test]
async fn the_helper_errors_outside_an_application() {
    match requests().await {
        Err(error) => assert!(error.downcast_ref::<NoApplication>().is_some()),
        Ok(_) => panic!("resolved outside an application"),
    }
}

#[tokio::test]
async fn the_manager_errors_outside_an_application() {
    let created = RequestsManager.create(NewRequest::new()).await;
    assert!(
        matches!(created, Err(RequestsError::Framework(ref error)) if error.downcast_ref::<NoApplication>().is_some())
    );
    let due = RequestsManager.expire_due(true, 100).await;
    assert!(matches!(due, Err(RequestsError::Framework(_))));
}

#[tokio::test]
async fn the_fake_errors_outside_an_application_instead_of_panicking() {
    let created = requests_for_rust_laravel::RequestsFake::new()
        .create(NewRequest::new())
        .await;
    assert!(
        matches!(created, Err(RequestsError::Framework(ref error)) if error.downcast_ref::<NoApplication>().is_some())
    );
}
