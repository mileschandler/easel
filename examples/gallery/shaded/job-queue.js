function draw(t) {
  clear("#172137");
  rect(-5,-5,330,190,{linear:[0,0,0,1],stops:["#27394e","#17283c","#101b2d"]});
  text(160,18,"JOB QUEUE WITH RETRIES",14,"#e2e8e5","center");
  const brass=shade("#ffe2a3","#e7ab69","#a06766","round");
  const metal=shade("#586f86","#354d66","#26384f");
  const stations=[[37,"Producer"],[114,"Queue"],[191,"Worker"],[270,"Dead letter"]];
  line(35,88,270,88,"#64788b",3);
  for(const [x,label] of stations) {
    rect(x-32,58,64,52,metal);
    line(x-27,60,x+26,60,"#8a98a2",1);
    text(x,71,label,9,"#e6e9e4","center");
  }
  for(let i=0;i<3;i++) rect(99+i*10,86,7,10,"#73888e");
  circle(191,90,9,shade("#b3d0c4","#68aa9e","#487188","round"));
  for(let i=0;i<3;i++) line(256+i*10,89,261+i*10,89,"#a66e78",2);
  const p=Math.min(t,30);
  const [x,y]=track(p,[[0,37,94],[3,114,94],[6,191,94],[9,191,94],[12,153,120],[15,114,94],[18,191,94],[21,191,94],[25,270,94],[30,270,94]]);
  ellipse(x+1,y+5,8,2,"#243245");
  circle(x,y,6,(p>=8&&p<15)||p>=20?shade("#ffdab0","#e18471","#995872","round"):brass);
  const caption=p<3?"Producer submits a job":p<6?"Worker takes the job":p<9?"First attempt fails":p<15?"Return to queue for a retry":p<20?"Worker tries again":p<25?"Second failure": "Job enters the dead-letter queue";
  text(160,149,caption,11,"#eacba7","center");
}
