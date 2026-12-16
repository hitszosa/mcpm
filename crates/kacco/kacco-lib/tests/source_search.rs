//! HTTP contract checks for search filters, pagination, and provider-reported project metadata.

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

use kacco_lib::source::{
    ContentKind, ProjectId, ProjectRef, SearchQuery, Source, SourceId,
    curseforge::CurseForgeSource, modrinth::ModrinthSource,
};
use serde_json::{Value, json};

#[test]
fn search_filters_use_native_or_groups_and_keep_platform_pagination() {
    for curseforge in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for mode in 0..3 {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "search request timed out");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split_whitespace().nth(1).unwrap();
                let url = url::Url::parse(&format!("http://localhost{path}")).unwrap();
                let params: HashMap<_, _> = url.query_pairs().into_owned().collect();
                assert_eq!(
                    params[if curseforge { "searchFilter" } else { "query" }],
                    "机械 & Rails"
                );
                if curseforge {
                    assert_eq!(url.path(), "/mods/search");
                    assert_eq!(params["gameId"], "432");
                    assert_eq!(params["classId"], "6");
                    assert_eq!(params["index"], "20");
                    assert_eq!(params["pageSize"], "10");
                    match mode {
                        0 => {
                            assert_eq!(
                                serde_json::from_str::<Value>(&params["gameVersions"]).unwrap(),
                                json!(["1.20.1", "1.21.1"])
                            );
                            assert_eq!(
                                serde_json::from_str::<Value>(&params["modLoaderTypes"]).unwrap(),
                                json!([1, 6])
                            );
                            assert!(
                                !params.contains_key("gameVersion")
                                    && !params.contains_key("modLoaderType")
                            );
                        }
                        1 => {
                            assert_eq!(params["gameVersion"], "1.20.1");
                            assert_eq!(params["modLoaderType"], "1");
                            assert!(
                                !params.contains_key("gameVersions")
                                    && !params.contains_key("modLoaderTypes")
                            );
                        }
                        _ => assert!(!params.keys().any(|key| {
                            [
                                "gameVersion",
                                "gameVersions",
                                "modLoaderType",
                                "modLoaderTypes",
                            ]
                            .contains(&key.as_str())
                        })),
                    }
                } else {
                    assert_eq!(url.path(), "/search");
                    assert_eq!(params["offset"], "20");
                    assert_eq!(params["limit"], "10");
                    let facets: Value = serde_json::from_str(&params["facets"]).unwrap();
                    assert_eq!(
                        facets,
                        match mode {
                            0 => json!([
                                ["project_type:mod"],
                                ["versions:1.20.1", "versions:1.21.1"],
                                ["categories:forge", "categories:neoforge"]
                            ]),
                            1 => json!([
                                ["project_type:mod"],
                                ["versions:1.20.1"],
                                ["categories:forge"]
                            ]),
                            _ => json!([["project_type:mod"]]),
                        }
                    );
                }
                let body = if curseforge {
                    let mut project = json!({
                        "id": 123, "gameId": 432, "classId": 6,
                        "name": "Create", "summary": "A mod", "slug": "create", "links": {}
                    });
                    if mode == 0 {
                        project["categories"] = json!([{"slug":"technology"}, {"slug":"technology"}]);
                        project["latestFilesIndexes"] = json!([
                            {"gameVersion":"1.20.1", "modLoader":1},
                            {"gameVersion":"1.20.1", "modLoader":null},
                            {"gameVersion":"1.21.1", "modLoader":999}
                        ]);
                        project["latestEarlyAccessFilesIndexes"] = json!([
                            {"gameVersion":"1.21.1", "modLoader":6}
                        ]);
                        project["latestFiles"] = json!([{"sortableGameVersions":[
                            {"gameVersionName":"Forge", "gameVersion":"", "gameVersionTypeId":68441},
                            {"gameVersionName":"Fabric", "gameVersion":"", "gameVersionTypeId":68441},
                            {"gameVersionName":"1.19.2", "gameVersion":"1.19.2", "gameVersionTypeId":73407},
                            {"gameVersionName":"Client", "gameVersion":"", "gameVersionTypeId":75208},
                            {"gameVersionName":"Server", "gameVersion":"", "gameVersionTypeId":75208}
                        ]}]);
                    }
                    json!({"data": [project], "pagination": {"index": 20, "totalCount": 100}})
                } else {
                    let mut project = json!({
                        "project_id":"abc123", "project_type":"mod", "title":"Create",
                        "description":"A mod", "slug":"create"
                    });
                    if mode == 0 {
                        project["categories"] = json!(["technology", "forge", "neoforge"]);
                        project["versions"] = json!(["1.20.1", "1.21.1"]);
                    }
                    json!({"hits": [project], "offset": 20, "total_hits": 100})
                }
                .to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap();
            let source: Box<dyn Source> = if curseforge {
                Box::new(
                    CurseForgeSource::with_endpoint(
                        SourceId("test".into()),
                        client,
                        endpoint.parse().unwrap(),
                        None,
                    )
                    .unwrap(),
                )
            } else {
                Box::new(
                    ModrinthSource::with_endpoint(
                        SourceId("test".into()),
                        client,
                        endpoint.parse().unwrap(),
                    )
                    .unwrap(),
                )
            };
            let mut query = SearchQuery {
                query: "机械 & Rails".into(),
                game_versions: vec!["1.20.1".into(), "1.21.1".into()],
                loaders: vec!["forge".into(), "neoforge".into()],
                offset: 20,
                limit: 10,
                ..Default::default()
            };
            for mode in 0..3 {
                let page = source.search(&query).await.unwrap();
                assert_eq!(page.offset, 20);
                assert_eq!(page.total, Some(100));
                let project = &page.projects[0];
                if mode == 0 {
                    if curseforge {
                        assert_eq!(project.categories, ["technology"]);
                        assert_eq!(project.loaders, ["forge", "neoforge", "fabric"]);
                        assert_eq!(project.game_versions, ["1.20.1", "1.21.1", "1.19.2"]);
                    } else {
                        assert_eq!(project.categories, ["technology", "forge", "neoforge"]);
                        assert_eq!(project.loaders, ["forge", "neoforge"]);
                        assert_eq!(project.game_versions, ["1.20.1", "1.21.1"]);
                    }
                } else {
                    assert!(project.categories.is_empty());
                    assert!(project.loaders.is_empty());
                    assert!(project.game_versions.is_empty());
                }
                if mode == 0 {
                    query.game_versions.truncate(1);
                    query.loaders.truncate(1);
                } else {
                    query.game_versions.clear();
                    query.loaders.clear();
                }
            }
        });
        server.join().unwrap();
    }
}

#[test]
fn plugin_search_uses_provider_plugin_filters_and_accepts_plugin_projects() {
    for curseforge in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for step in 0..2 {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "plugin request timed out");
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    assert!(count > 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split_whitespace().nth(1).unwrap();
                let url = url::Url::parse(&format!("http://localhost{path}")).unwrap();
                let params: HashMap<_, _> = url.query_pairs().into_owned().collect();

                let body = match (curseforge, step) {
                    (false, 0) => {
                        assert_eq!(url.path(), "/search");
                        let facets: Value = serde_json::from_str(&params["facets"]).unwrap();
                        assert_eq!(
                            facets,
                            json!([
                                ["project_type:plugin"],
                                ["versions:1.21.4"],
                                ["categories:paper", "categories:folia"]
                            ])
                        );
                        json!({
                            "hits": [
                                {
                                    "project_id": "plug1",
                                    "project_type": "plugin",
                                    "title": "Spark",
                                    "description": "Profiler plugin",
                                    "slug": "spark",
                                    "categories": [
                                        "optimization",
                                        "paper",
                                        "purpur",
                                        "spigot",
                                        "bukkit",
                                        "folia",
                                        "leaves"
                                    ],
                                    "versions": ["1.21.4"]
                                },
                                {
                                    "project_id": "dual1",
                                    "project_type": "mod",
                                    "title": "LuckPerms",
                                    "description": "Dual mod and plugin",
                                    "slug": "luckperms",
                                    "categories": ["utility", "fabric", "paper"],
                                    "versions": ["1.21.4"]
                                }
                            ],
                            "offset": 0,
                            "total_hits": 2
                        })
                    }
                    (false, _) => {
                        assert_eq!(url.path(), "/project/plug1");
                        json!({
                            "id": "plug1",
                            "project_type": "plugin",
                            "slug": "spark",
                            "title": "Spark",
                            "description": "Profiler plugin",
                            "body": "# Spark",
                            "categories": ["optimization"],
                            "game_versions": ["1.21.4"],
                            "loaders": ["paper", "folia"]
                        })
                    }
                    (true, 0) => {
                        assert_eq!(url.path(), "/mods/search");
                        assert_eq!(params["gameId"], "432");
                        assert_eq!(params["classId"], "5");
                        assert_eq!(params["gameVersion"], "1.21.4");
                        assert!(
                            !params.contains_key("modLoaderType")
                                && !params.contains_key("modLoaderTypes")
                        );
                        json!({
                            "data": [{
                                "id": 31043,
                                "gameId": 432,
                                "classId": 5,
                                "name": "WorldEdit for Bukkit",
                                "summary": "Map editor",
                                "slug": "worldedit",
                                "links": {}
                            }],
                            "pagination": {"index": 0, "totalCount": 1}
                        })
                    }
                    (true, _) => {
                        assert_eq!(url.path(), "/mods/31043");
                        json!({
                            "data": {
                                "id": 31043,
                                "gameId": 432,
                                "classId": 5,
                                "name": "WorldEdit for Bukkit",
                                "summary": "Map editor",
                                "slug": "worldedit",
                                "links": {}
                            }
                        })
                    }
                }
                .to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap();
            let source: Box<dyn Source> = if curseforge {
                Box::new(
                    CurseForgeSource::with_endpoint(
                        SourceId("test".into()),
                        client,
                        endpoint.parse().unwrap(),
                        None,
                    )
                    .unwrap(),
                )
            } else {
                Box::new(
                    ModrinthSource::with_endpoint(
                        SourceId("test".into()),
                        client,
                        endpoint.parse().unwrap(),
                    )
                    .unwrap(),
                )
            };

            if curseforge {
                let err = source
                    .search(&SearchQuery {
                        content_kind: ContentKind::Plugin,
                        loaders: vec!["paper".into()],
                        ..Default::default()
                    })
                    .await
                    .unwrap_err();
                assert!(
                    err.to_string().contains("unsupported CurseForge"),
                    "{err}"
                );

                let page = source
                    .search(&SearchQuery {
                        content_kind: ContentKind::Plugin,
                        game_versions: vec!["1.21.4".into()],
                        ..Default::default()
                    })
                    .await
                    .unwrap();
                assert_eq!(page.projects.len(), 1);
                assert_eq!(page.projects[0].reference.id, ProjectId("31043".into()));

                let info = source
                    .get_project_info(&ProjectRef {
                        source: SourceId("test".into()),
                        id: ProjectId("31043".into()),
                    })
                    .await
                    .unwrap();
                assert_eq!(info.name, "WorldEdit for Bukkit");
            } else {
                let page = source
                    .search(&SearchQuery {
                        content_kind: ContentKind::Plugin,
                        game_versions: vec!["1.21.4".into()],
                        loaders: vec!["paper".into(), "folia".into()],
                        ..Default::default()
                    })
                    .await
                    .unwrap();
                assert_eq!(page.projects.len(), 2);
                assert_eq!(
                    page.projects[0].loaders,
                    ["paper", "purpur", "spigot", "bukkit", "folia", "leaves"]
                );
                assert_eq!(page.projects[1].loaders, ["fabric", "paper"]);

                let project = source
                    .get_project(&ProjectRef {
                        source: SourceId("test".into()),
                        id: ProjectId("plug1".into()),
                    })
                    .await
                    .unwrap();
                assert_eq!(project.info.loaders, ["paper", "folia"]);
            }
        });
        server.join().unwrap();
    }
}
