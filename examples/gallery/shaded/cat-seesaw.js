function draw(t) {
  clear("#a8d7da");
  rect(-6,-6,332,131,{linear:[0,0,0,1],stops:["#83becd","#afd7d7","#f7e3b7"]});
  circle(258,34,18,shade("#fff4c7","#ffe6a0","#eecb85","round"));
  for (const [x,y,w] of [[27,24,25],[168,34,19],[203,18,12]]) {
    rect(x,y,w,3,"#f4e6c5"); rect(x+5,y-2,w-10,2,"#f9efd6");
  }
  poly([[0,95],[33,80],[58,86],[94,66],[145,85],[199,70],[250,88],[290,74],[320,84],[320,126],[0,126]],"#80ada0");
  poly([[0,111],[38,92],[68,100],[114,86],[159,104],[218,90],[260,102],[300,91],[320,105],[320,132],[0,132]],"#679480");
  function tree(x,y,k) {
    rect(x-3*k,y,6*k,29*k,"#765741");
    line(x,y+8*k,x-9*k,y-4*k,"#765741",3*k);
    for(const [dx,dy,r] of [[-10,0,12],[8,-4,13],[-2,-11,15]]) {
      circle(x+dx*k,y+dy*k,r*k,shade("#c2c77f","#82a56e","#4e7861","round"));
    }
  }
  tree(15,96,1.1); tree(305,97,.85);
  rect(0,122,320,58,shade("#b7be78","#a6b66b","#78995e"));
  for (let i=0;i<65;i++) {
    const x=(i*71+i*i)%319,y=125+(i*23)%53;
    line(x,y,x+2,y-2,i%4===0?"#dde09a":"#88a565",1);
  }
  ellipse(164,151,85,5,"#8ba263");
  ellipse(165,151,29,3,"#708659");
  poly([[143,151],[160,121],[179,151]],"#634b40");
  poly([[144,149],[159,124],[164,149]],"#bc8054");
  poly([[164,149],[159,124],[177,149]],"#89563e");
  group(160,122,13*Math.sin(t*1.8),()=>{
    rect(-102,-4,204,8,"#834831"); rect(-101,-5,202,3,"#e0a568");
    rect(-100,-2,201,3,"#bd794c");
    for(let i=0;i<10;i++) line(-94+i*19,0,-85+i*19,0,"#a56844",1);
    // Each letter is a painted cluster. Dark outlines join the ears, back and curling tail.
    const cat=[
      "......K...K..............",".....KHK.KHK.............",".....KHTKTHK.............",
      ".....KHHHHHK.............","....KHHCHCHHK............","....KHKHWHWHK............",
      "....KHHWWNWWK............",".....KHHWWWHK............","......KTHHHHTK.....KKK...",
      "......KHTTTHHTK...KHHTK..",".....KHHHTTHHHTK..KHTK...",".....KHWHHHTHHTK...KHTK..",
      ".....KWHHHHTHHTK...KHTK..",".....KWWHTTHHTTK..KTHTK..",".....KWWHTHHHTTTKKTTTK...",
      "....KWWKKTTKWWTTTTTK.....","....KKKKKKKKKKKKKKK......"];
    sprite(-90,-5-cat.length*2,cat,{K:"#50383e",T:"#a86345",H:"#dc9559",C:"#fac77c",W:"#ffe3ae",N:"#c47772"},2);
    const bird=[
      ".......KKKK.......",".....KHHLLHHK.....","....KHHHHLWHK.....","....KHHHHWKKKK....",
      "...KHLHHHWWKBBK...","..KLLLHHTWWKKK....","KDHLLLTTTWWK......",".KDDTTTWWWK.......",
      "..KTTTWWWK........","...KKKKKK.........",".....B.B..........","....BB.BB........."];
    sprite(61,-5-bird.length*2,bird,{K:"#3f3d49",D:"#526879",L:"#78a4a0",H:"#e6b965",T:"#bb8150",W:"#ffe0a1",B:"#9b6448"},2);
    circle(0,1,4,"#64544a"); circle(-1,0,2,"#edd3a1");
  });
}
